# SPDX-License-Identifier: Apache-2.0
"""Zero-dependency pure-Python Apple UDIF UDZO (.dmg) writer and payload verifier.

Eliminates external host dependencies on `genisoimage` / `mkisofs`, CMake-built
`libdmg-hfsplus`, and host filesystem `os.symlink()` privileges across Linux,
native Windows (non-admin NTFS), and Android Termux (`aarch64` Bionic):

1. Inner filesystem layer (`IsoRockRidgeImage`):
   - Streams a standards-compliant ISO 9660 + SUSP 1.12 + Rock Ridge (RRIP 1.12)
     filesystem image in 2048-byte logical blocks with constant memory overhead.
   - Injects `/Applications` drag-and-drop symlinks and nested `.framework`
     symlinks directly in memory (`SL` + `PX` `0o120777`) with zero host
     `os.symlink()` calls.
   - Enforces POSIX `0o100755` executable bits on 64-bit/Universal Mach-O
     binaries and `#!` scripts (`PX` 44-byte RRIP 1.12 entries with unique
     deterministic inode numbers), bypassing Windows NTFS permission loss.
   - Supports arbitrarily long UTF-8 / CJK filenames and deep symlink targets
     via multi-chunk `NM`/`SL` records and SUSP `CE` Continuation Area sectors.

2. Outer Apple container layer (`create_udzo_dmg`):
   - Wraps the inner image into a flattened UDIF v4 `UDZO` `.dmg` container
     using fine-grained `0x00000000` sparse zero-fill run splitting (`>= 32 KiB`
     contiguous zero runs cost 0 bytes on disk) and `0x80000005` zlib compressed
     chunks (`<= 1 MiB` / 2048 UDIF 512-byte sectors per run), a 204-byte
     big-endian `mish` (`BLKXTable`) resource-fork XML `<plist>`, IEEE CRC-32
     data/master checksums, and a 512-byte `koly` trailer ready for `rcodesign`.

3. Mount-free deep payload auditor (`verify_udzo_payload`):
   - Verifies `koly` v4 trailer, DataFork CRC-32, MasterChecksum CRC-32, and
     `mish` partition uncompressed CRC-32 in bounded memory, then decompresses
     and walks the inner Rock Ridge tree to assert `/Applications` symlink
     targets and `0o755` Mach-O executable bits on any OS without mounting.
"""

from __future__ import annotations

import datetime
import os
import plistlib
import re
import stat
import struct
import uuid
import zipfile
import zlib
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Iterable, Iterator, Mapping, Sequence

ISO_SECTOR_SIZE = 2048
UDIF_SECTOR_SIZE = 512
ISO_TO_UDIF_SECTORS = ISO_SECTOR_SIZE // UDIF_SECTOR_SIZE  # 4
DEFAULT_CHUNK_SECTORS = 2048  # 2048 * 512 B = 1 MiB max per UDZO zlib run
MIN_SPARSE_ZERO_ISO_SECTORS = 16  # 16 * 2048 B = 32 KiB (64 UDIF sectors) triggers 0x00000000 run

KOLY_MAGIC = b"koly"
KOLY_VERSION = 4
KOLY_SIZE = 512
UDIF_FLAGS_FLATTENED = 0x00000001
UDIF_IMAGE_TYPE_DEVICE = 1
UDIF_CHECKSUM_TYPE_CRC32 = 2
UDIF_CHECKSUM_BIT_SIZE = 32

MISH_MAGIC = b"mish"
MISH_VERSION = 1
MISH_HEADER_SIZE = 204
MISH_ENTRY_SIZE = 40

BLKX_ZERO_FILL = 0x00000000
BLKX_RAW = 0x00000001
BLKX_FREE = 0x00000002
BLKX_COMMENT = 0x7FFFFFFE
BLKX_ZLIB = 0x80000005
BLKX_TERMINATOR = 0xFFFFFFFF

MACHO_MAGICS: frozenset[bytes] = frozenset(
    {
        b"\xfe\xed\xfa\xcf",  # MH_MAGIC_64 (BE)
        b"\xcf\xfa\xed\xfe",  # MH_CIGAM_64 (LE)
        b"\xfe\xed\xfa\xce",  # MH_MAGIC (BE)
        b"\xce\xfa\xed\xfe",  # MH_CIGAM (LE)
        b"\xca\xfe\xba\xbe",  # FAT_MAGIC (BE)
        b"\xbe\xba\xfe\xca",  # FAT_CIGAM (LE)
        b"\xca\xfe\xba\xbf",  # FAT_MAGIC_64 (BE)
        b"\xbf\xba\xfe\xca",  # FAT_CIGAM_64 (LE)
    }
)

_ZERO_ISO_SECTOR = b"\x00" * ISO_SECTOR_SIZE
_CRC_ZERO_BLOCK_64K = b"\x00" * 65536
_DETERMINISTIC_TIMESTAMP = datetime.datetime(2026, 1, 1, 0, 0, 0, tzinfo=datetime.timezone.utc)
_DETERMINISTIC_SEGMENT_UUID = uuid.UUID("85260000-0000-4000-8000-000000001400")

_RRIP_EXT_ID = b"RRIP_1991A"
_RRIP_EXT_DESC = b"THE ROCK RIDGE INTERCHANGE PROTOCOL PROVIDES POSIX FILE SYSTEM SUPPORT"
_RRIP_EXT_SRC = b"IEEE P1282 / ROCK RIDGE INTERCHANGE PROTOCOL 1.12"


class UdzoFormatError(RuntimeError):
    """Raised when a UDIF UDZO image or its inner Rock Ridge payload fails verification."""


@dataclass(frozen=True)
class VirtualSymlink:
    """In-memory symbolic link injected into the image without touching the host disk."""

    rel_path: str
    target: str


@dataclass(frozen=True)
class RockRidgeEntryInfo:
    """Parsed entry from an audited UDZO inner Rock Ridge filesystem."""

    path: str
    mode: int
    size: int
    inode: int
    is_dir: bool
    is_symlink: bool
    symlink_target: str = ""
    extent_lba: int = 0


@dataclass(frozen=True)
class UdzoPayloadVerificationResult:
    """Detailed verification report produced by `verify_udzo_payload()`."""

    path: Path
    file_size: int
    uncompressed_bytes: int
    sector_count: int
    chunk_count: int
    zlib_chunks: int
    zero_chunks: int
    data_fork_crc32: int
    partition_crc32: int
    master_crc32: int
    volume_id: str
    entries: Mapping[str, RockRidgeEntryInfo]


def _both16(val: int) -> bytes:
    return struct.pack("<H", val) + struct.pack(">H", val)


def _both32(val: int) -> bytes:
    return struct.pack("<I", val) + struct.pack(">I", val)


def _crc32_zeros(seed_crc: int, byte_count: int) -> int:
    crc = seed_crc
    rem = byte_count
    while rem > 0:
        step = min(65536, rem)
        crc = zlib.crc32(_CRC_ZERO_BLOCK_64K[:step], crc) & 0xFFFFFFFF
        rem -= step
    return crc


def _pack_udif_checksum(crc32_u32: int) -> bytes:
    """Pack a 136-byte big-endian `UDIFChecksum` struct (`type=2, size=32, data[128]`)."""
    return struct.pack(
        ">III124s",
        UDIF_CHECKSUM_TYPE_CRC32,
        UDIF_CHECKSUM_BIT_SIZE,
        crc32_u32 & 0xFFFFFFFF,
        b"\x00" * 124,
    )


def _iso_dir_datetime(dt: datetime.datetime) -> bytes:
    utc = dt.astimezone(datetime.timezone.utc)
    return struct.pack(
        "BBBBBBb",
        max(0, min(255, utc.year - 1900)),
        utc.month,
        utc.day,
        utc.hour,
        utc.minute,
        utc.second,
        0,
    )


def _iso_pvd_datetime(dt: datetime.datetime) -> bytes:
    utc = dt.astimezone(datetime.timezone.utc)
    ascii_ts = (
        f"{utc.year:04d}{utc.month:02d}{utc.day:02d}"
        f"{utc.hour:02d}{utc.minute:02d}{utc.second:02d}00"
    ).encode("ascii")
    return ascii_ts + b"\x00"


def _pad_iso_str(text: str, length: int, *, allow_lower: bool = False) -> bytes:
    cleaned = text if allow_lower else text.upper()
    cleaned = re.sub(r"[^A-Z0-9_ .-]" if not allow_lower else r"[^\x20-\x7E]", "_", cleaned)
    raw = cleaned.encode("ascii", errors="replace")[:length]
    return raw.ljust(length, b" ")


def is_executable_payload(file_path: Path) -> bool:
    """Detect whether a host file should receive POSIX `0755` inside a macOS image.

    Inspects Mach-O / Universal magic bytes and `#!` script headers directly so
    binaries staged on Windows NTFS (`st_mode` lacking execute bits) still receive
    `0o100755` inside the `.dmg`.
    """
    try:
        with open(file_path, "rb") as fh:
            head = fh.read(4)
    except OSError:
        return False
    if len(head) >= 4 and head[:4] in MACHO_MAGICS:
        return True
    if head.startswith(b"#!"):
        return True
    if os.name != "nt":
        try:
            st = file_path.lstat()
            if bool(st.st_mode & (stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)):
                return True
        except OSError:
            pass
    return False


def _encode_susp_sp() -> bytes:
    return b"SP\x07\x01\xbe\xef\x00"


def _encode_susp_ce(block_lba: int, offset: int, length: int) -> bytes:
    return b"CE\x1c\x01" + _both32(block_lba) + _both32(offset) + _both32(length)


def _encode_susp_er() -> bytes:
    return (
        struct.pack(
            "2sBBBBBB",
            b"ER",
            8 + len(_RRIP_EXT_ID) + len(_RRIP_EXT_DESC) + len(_RRIP_EXT_SRC),
            1,
            len(_RRIP_EXT_ID),
            len(_RRIP_EXT_DESC),
            len(_RRIP_EXT_SRC),
            1,
        )
        + _RRIP_EXT_ID
        + _RRIP_EXT_DESC
        + _RRIP_EXT_SRC
    )


def _encode_rrip_px(mode: int, nlink: int, uid: int, gid: int, inode: int) -> bytes:
    return (
        b"PX\x2c\x01"
        + _both32(mode)
        + _both32(nlink)
        + _both32(uid)
        + _both32(gid)
        + _both32(inode)
    )


def _encode_rrip_tf(dt: datetime.datetime) -> bytes:
    ts = _iso_dir_datetime(dt)
    return b"TF\x1a\x01\x0e" + ts + ts + ts


def _encode_rrip_nm_chunks(name: str) -> list[bytes]:
    raw = name.encode("utf-8")
    if not raw:
        return []
    max_chunk = 120
    chunks: list[bytes] = []
    for idx in range(0, len(raw), max_chunk):
        piece = raw[idx : idx + max_chunk]
        is_last = (idx + max_chunk) >= len(raw)
        flags = 0x00 if is_last else 0x01
        chunks.append(struct.pack("2sBBB", b"NM", 5 + len(piece), 1, flags) + piece)
    return chunks


def _encode_rrip_sl_chunks(target: str) -> list[bytes]:
    if not target:
        raise ValueError("Symbolic link target must be non-empty")

    components: list[bytes] = []
    if target.startswith("/"):
        components.append(b"\x08\x00")

    for seg in target.split("/"):
        if not seg:
            continue
        if seg == ".":
            components.append(b"\x02\x00")
        elif seg == "..":
            components.append(b"\x04\x00")
        else:
            raw_seg = seg.encode("utf-8")
            max_seg = 110
            for off in range(0, len(raw_seg), max_seg):
                piece = raw_seg[off : off + max_seg]
                c_flag = 0x00 if (off + max_seg) >= len(raw_seg) else 0x01
                components.append(struct.pack("BB", c_flag, len(piece)) + piece)

    if not components:
        components.append(b"\x02\x00")

    sl_entries: list[bytes] = []
    cur_buf = bytearray()
    for idx, comp in enumerate(components):
        is_last_comp = idx == len(components) - 1
        if cur_buf and (5 + len(cur_buf) + len(comp) > 128):
            sl_entries.append(
                struct.pack("2sBBB", b"SL", 5 + len(cur_buf), 1, 0x01) + bytes(cur_buf)
            )
            cur_buf.clear()
        cur_buf.extend(comp)
        if is_last_comp:
            sl_entries.append(
                struct.pack("2sBBB", b"SL", 5 + len(cur_buf), 1, 0x00) + bytes(cur_buf)
            )
            cur_buf.clear()

    return sl_entries


@dataclass
class _FsNode:
    name: str
    is_dir: bool
    is_symlink: bool = False
    symlink_target: str = ""
    host_path: Path | None = None
    size: int = 0
    mode: int = 0
    inode: int = 0
    mtime: datetime.datetime = _DETERMINISTIC_TIMESTAMP
    iso_id: bytes = b""
    parent: _FsNode | None = None
    children: list[_FsNode] = field(default_factory=list)

    dir_sector_count: int = 1
    extent_lba: int = 0
    path_table_index: int = 1
    planned_records: list[_PlannedRecord] = field(default_factory=list)

    @property
    def nlink(self) -> int:
        if self.is_dir:
            return 2 + sum(1 for c in self.children if c.is_dir)
        return 1


@dataclass
class _ContinuationSlice:
    sector_index: int
    offset: int
    payload: bytes


@dataclass
class _PlannedRecord:
    kind: str
    target_node: _FsNode
    iso_fi: bytes
    inline_susp: list[bytes]
    ce_slice: _ContinuationSlice | None
    record_length: int


def _assign_iso_identifiers(children: list[_FsNode]) -> None:
    """Assign unique, deterministic uppercase ISO 9660 Level 1 identifiers to sibling nodes."""
    used: set[bytes] = set()
    for idx, child in enumerate(sorted(children, key=lambda n: n.name)):
        stem_clean = re.sub(r"[^A-Z0-9_]", "_", Path(child.name).stem.upper()).strip("_") or "ITEM"
        ext_clean = re.sub(r"[^A-Z0-9_]", "_", Path(child.name).suffix.lstrip(".").upper())[:3]

        if child.is_dir:
            cand_str = stem_clean[:8]
            if cand_str.encode("ascii") in used:
                prefix = stem_clean[:4].ljust(4, "_")
                cand_str = f"{prefix}{idx + 1:04d}"[:8]
            iso_bytes = cand_str.encode("ascii")
        else:
            base = stem_clean[:8]
            cand_str = f"{base}.{ext_clean};1" if ext_clean else f"{base}.;1"
            if cand_str.encode("ascii") in used:
                prefix = stem_clean[:4].ljust(4, "_")
                cand_str = (
                    f"{prefix}{idx + 1:04d}.{ext_clean};1"
                    if ext_clean
                    else f"{prefix}{idx + 1:04d}.;1"
                )
            iso_bytes = cand_str.encode("ascii")

        used.add(iso_bytes)
        child.iso_id = iso_bytes

    children.sort(key=lambda n: n.iso_id)


class IsoRockRidgeImage:
    """Two-pass constant-memory ISO 9660 + Rock Ridge (RRIP 1.12) logical block generator."""

    def __init__(
        self,
        *,
        volume_name: str,
        root_node: _FsNode,
        timestamp: datetime.datetime = _DETERMINISTIC_TIMESTAMP,
    ) -> None:
        self.volume_name = volume_name[:32] or "APPLE_CROSS"
        self.root = root_node
        self.timestamp = timestamp

        self._dirs_bfs: list[_FsNode] = []
        self._files_ordered: list[_FsNode] = []
        self._ce_sectors: list[bytearray] = []
        self._l_path_lba = 18
        self._m_path_lba = 19
        self._path_table_bytes_l = b""
        self._path_table_bytes_m = b""
        self._ce_base_lba = 0
        self.total_iso_sectors = 0

        self._plan_layout()

    def _alloc_ce_slice(self, payload: bytes) -> _ContinuationSlice:
        if len(payload) > ISO_SECTOR_SIZE:
            raise ValueError(f"Continuation payload ({len(payload)} B) exceeds 2048 B sector size")
        if not self._ce_sectors or (len(self._ce_sectors[-1]) + len(payload) > ISO_SECTOR_SIZE):
            self._ce_sectors.append(bytearray())
        sec_idx = len(self._ce_sectors) - 1
        off = len(self._ce_sectors[-1])
        self._ce_sectors[-1].extend(payload)
        return _ContinuationSlice(sector_index=sec_idx, offset=off, payload=payload)

    def _plan_single_record(
        self,
        *,
        kind: str,
        target_node: _FsNode,
        iso_fi: bytes,
        susp_entries: list[bytes],
        force_ce_entries: list[bytes] | None = None,
    ) -> _PlannedRecord:
        base_len = 33 + len(iso_fi) + ((len(iso_fi) + 1) % 2)
        max_inline = 254 - base_len

        inline: list[bytes] = []
        overflow: list[bytes] = []

        total_if_inline = sum(len(x) for x in susp_entries)
        if not force_ce_entries and total_if_inline <= max_inline:
            inline = list(susp_entries)
            ce_slice = None
            sua_len = total_if_inline
        else:
            budget = max_inline - 28
            used = 0
            for idx, entry in enumerate(susp_entries):
                if used + len(entry) <= budget and not overflow:
                    inline.append(entry)
                    used += len(entry)
                else:
                    overflow.extend(susp_entries[idx:])
                    break
            if force_ce_entries:
                overflow.extend(force_ce_entries)
            ce_payload = b"".join(overflow)
            ce_slice = self._alloc_ce_slice(ce_payload)
            sua_len = used + 28

        rec_len = base_len + sua_len
        if rec_len % 2 == 1:
            rec_len += 1
        if rec_len > 254:
            raise AssertionError(f"Directory record exceeded 254 bytes: {rec_len}")

        return _PlannedRecord(
            kind=kind,
            target_node=target_node,
            iso_fi=iso_fi,
            inline_susp=inline,
            ce_slice=ce_slice,
            record_length=rec_len,
        )

    def _plan_directory(self, dir_node: _FsNode, *, is_root: bool) -> None:
        _assign_iso_identifiers(dir_node.children)
        records: list[_PlannedRecord] = []

        dot_susp: list[bytes] = []
        dot_ce_extra: list[bytes] = []
        if is_root:
            dot_susp.append(_encode_susp_sp())
            dot_ce_extra.append(_encode_susp_er())
        dot_susp.append(_encode_rrip_px(dir_node.mode, dir_node.nlink, 0, 0, dir_node.inode))
        dot_susp.append(_encode_rrip_tf(dir_node.mtime))
        records.append(
            self._plan_single_record(
                kind="dot",
                target_node=dir_node,
                iso_fi=b"\x00",
                susp_entries=dot_susp,
                force_ce_entries=dot_ce_extra or None,
            )
        )

        parent_node = dir_node.parent if dir_node.parent is not None else dir_node
        dotdot_susp = [
            _encode_rrip_px(parent_node.mode, parent_node.nlink, 0, 0, parent_node.inode),
            _encode_rrip_tf(parent_node.mtime),
        ]
        records.append(
            self._plan_single_record(
                kind="dotdot",
                target_node=parent_node,
                iso_fi=b"\x01",
                susp_entries=dotdot_susp,
            )
        )

        for child in dir_node.children:
            c_susp = [
                _encode_rrip_px(child.mode, child.nlink, 0, 0, child.inode),
                _encode_rrip_tf(child.mtime),
                *_encode_rrip_nm_chunks(child.name),
            ]
            if child.is_symlink:
                c_susp.extend(_encode_rrip_sl_chunks(child.symlink_target))
            records.append(
                self._plan_single_record(
                    kind="child",
                    target_node=child,
                    iso_fi=child.iso_id,
                    susp_entries=c_susp,
                )
            )

        sectors_used = 1
        offset_in_sector = 0
        for rec in records:
            if offset_in_sector + rec.record_length > ISO_SECTOR_SIZE:
                sectors_used += 1
                offset_in_sector = 0
            offset_in_sector += rec.record_length

        dir_node.planned_records = records
        dir_node.dir_sector_count = sectors_used

    def _build_path_tables(self) -> tuple[bytes, bytes]:
        buf_l = bytearray()
        buf_m = bytearray()
        for idx, dnode in enumerate(self._dirs_bfs, start=1):
            dnode.path_table_index = idx
            ident = b"\x00" if dnode is self.root else dnode.iso_id
            parent_idx = 1 if dnode.parent is None else dnode.parent.path_table_index
            pad = b"\x00" if (len(ident) % 2 == 1) else b""
            buf_l.extend(struct.pack("<BBIH", len(ident), 0, dnode.extent_lba, parent_idx) + ident + pad)
            buf_m.extend(struct.pack(">BBIH", len(ident), 0, dnode.extent_lba, parent_idx) + ident + pad)
        return bytes(buf_l), bytes(buf_m)

    def _plan_layout(self) -> None:
        queue: list[_FsNode] = [self.root]
        while queue:
            cur = queue.pop(0)
            self._dirs_bfs.append(cur)
            self._plan_directory(cur, is_root=(cur is self.root))
            for child in cur.children:
                if child.is_dir:
                    queue.append(child)
                elif not child.is_symlink:
                    self._files_ordered.append(child)

        dummy_l, _ = self._build_path_tables()
        pt_sectors = max(1, (len(dummy_l) + ISO_SECTOR_SIZE - 1) // ISO_SECTOR_SIZE)

        cur_lba = 18
        self._l_path_lba = cur_lba
        cur_lba += pt_sectors
        self._m_path_lba = cur_lba
        cur_lba += pt_sectors

        for dnode in self._dirs_bfs:
            dnode.extent_lba = cur_lba
            cur_lba += dnode.dir_sector_count

        self._ce_base_lba = cur_lba
        cur_lba += len(self._ce_sectors)

        for fnode in self._files_ordered:
            if fnode.size > 0:
                fnode.extent_lba = cur_lba
                cur_lba += (fnode.size + ISO_SECTOR_SIZE - 1) // ISO_SECTOR_SIZE
            else:
                fnode.extent_lba = 0

        self._path_table_bytes_l, self._path_table_bytes_m = self._build_path_tables()
        self.total_iso_sectors = cur_lba + 16

    def _encode_dir_record_bytes(self, rec: _PlannedRecord) -> bytes:
        node = rec.target_node
        if node.is_dir:
            ext_lba = node.extent_lba
            data_len = node.dir_sector_count * ISO_SECTOR_SIZE
            flags = 0x02
        elif node.is_symlink:
            ext_lba = 0
            data_len = 0
            flags = 0x00
        else:
            ext_lba = node.extent_lba
            data_len = node.size
            flags = 0x00

        pad_after_fi = b"\x00" if ((len(rec.iso_fi) + 1) % 2 == 1) else b""
        sua_parts = list(rec.inline_susp)
        if rec.ce_slice is not None:
            ce_lba = self._ce_base_lba + rec.ce_slice.sector_index
            sua_parts.append(
                _encode_susp_ce(ce_lba, rec.ce_slice.offset, len(rec.ce_slice.payload))
            )
        sua = b"".join(sua_parts)

        raw_len = 33 + len(rec.iso_fi) + len(pad_after_fi) + len(sua)
        tail_pad = b"\x00" if (raw_len % 2 == 1) else b""
        final_len = raw_len + len(tail_pad)
        if final_len != rec.record_length:
            raise AssertionError(
                f"Directory record length mismatch: planned {rec.record_length}, encoded {final_len}"
            )

        return (
            struct.pack("BB", final_len, 0)
            + _both32(ext_lba)
            + _both32(data_len)
            + _iso_dir_datetime(node.mtime)
            + struct.pack("BBB", flags, 0, 0)
            + _both16(1)
            + struct.pack("B", len(rec.iso_fi))
            + rec.iso_fi
            + pad_after_fi
            + sua
            + tail_pad
        )

    def _encode_pvd_root_record(self) -> bytes:
        return (
            struct.pack("BB", 34, 0)
            + _both32(self.root.extent_lba)
            + _both32(self.root.dir_sector_count * ISO_SECTOR_SIZE)
            + _iso_dir_datetime(self.timestamp)
            + struct.pack("BBB", 0x02, 0, 0)
            + _both16(1)
            + b"\x01\x00"
        )

    def _encode_pvd_sector(self) -> bytes:
        sec = bytearray(ISO_SECTOR_SIZE)
        sec[0] = 0x01
        sec[1:6] = b"CD001"
        sec[6] = 0x01
        sec[7] = 0x00
        sec[8:40] = _pad_iso_str("APPLE CROSS", 32)
        sec[40:72] = _pad_iso_str(self.volume_name, 32)
        sec[80:88] = _both32(self.total_iso_sectors)
        sec[120:124] = _both16(1)
        sec[124:128] = _both16(1)
        sec[128:132] = _both16(ISO_SECTOR_SIZE)
        sec[132:140] = _both32(len(self._path_table_bytes_l))
        sec[140:144] = struct.pack("<I", self._l_path_lba)
        sec[144:148] = struct.pack("<I", 0)
        sec[148:152] = struct.pack(">I", self._m_path_lba)
        sec[152:156] = struct.pack(">I", 0)
        sec[156:190] = self._encode_pvd_root_record()
        sec[190:318] = _pad_iso_str(self.volume_name, 128)
        sec[318:446] = _pad_iso_str("APPLE TOOLCHAIN ALTERNATIVE", 128)
        sec[446:574] = _pad_iso_str("APPLE_CROSS_UDIF_WRITER", 128)
        sec[574:702] = _pad_iso_str("APPLE_CROSS", 128)
        sec[702:739] = b" " * 37
        sec[739:776] = b" " * 37
        sec[776:813] = b" " * 37
        ts17 = _iso_pvd_datetime(self.timestamp)
        zero17 = b"0" * 16 + b"\x00"
        sec[813:830] = ts17
        sec[830:847] = ts17
        sec[847:864] = zero17
        sec[864:881] = ts17
        sec[881] = 0x01
        return bytes(sec)

    def _encode_terminator_sector(self) -> bytes:
        sec = bytearray(ISO_SECTOR_SIZE)
        sec[0] = 0xFF
        sec[1:6] = b"CD001"
        sec[6] = 0x01
        return bytes(sec)

    def iter_iso_sectors(self) -> Iterator[bytes]:
        """Yield 2048-byte logical blocks sequentially from LBA 0 to `total_iso_sectors - 1`."""
        emitted = 0

        for _ in range(16):
            yield _ZERO_ISO_SECTOR
            emitted += 1

        yield self._encode_pvd_sector()
        emitted += 1
        yield self._encode_terminator_sector()
        emitted += 1

        for pt_bytes in (self._path_table_bytes_l, self._path_table_bytes_m):
            pt_sectors = max(1, (len(pt_bytes) + ISO_SECTOR_SIZE - 1) // ISO_SECTOR_SIZE)
            padded = pt_bytes.ljust(pt_sectors * ISO_SECTOR_SIZE, b"\x00")
            for idx in range(pt_sectors):
                yield padded[idx * ISO_SECTOR_SIZE : (idx + 1) * ISO_SECTOR_SIZE]
                emitted += 1

        for dnode in self._dirs_bfs:
            if emitted != dnode.extent_lba:
                raise AssertionError(f"Directory LBA drift: at {emitted}, expected {dnode.extent_lba}")
            sec_buf = bytearray()
            dir_emitted = 0
            for rec in dnode.planned_records:
                rec_bytes = self._encode_dir_record_bytes(rec)
                if len(sec_buf) + len(rec_bytes) > ISO_SECTOR_SIZE:
                    yield bytes(sec_buf).ljust(ISO_SECTOR_SIZE, b"\x00")
                    sec_buf.clear()
                    emitted += 1
                    dir_emitted += 1
                sec_buf.extend(rec_bytes)
            yield bytes(sec_buf).ljust(ISO_SECTOR_SIZE, b"\x00")
            emitted += 1
            dir_emitted += 1
            if dir_emitted != dnode.dir_sector_count:
                raise AssertionError(
                    f"Directory sector count drift for {dnode.name}: {dir_emitted} != {dnode.dir_sector_count}"
                )

        if emitted != self._ce_base_lba:
            raise AssertionError(f"CE LBA drift: at {emitted}, expected {self._ce_base_lba}")
        for ce_sec in self._ce_sectors:
            yield bytes(ce_sec).ljust(ISO_SECTOR_SIZE, b"\x00")
            emitted += 1

        for fnode in self._files_ordered:
            if fnode.size <= 0:
                continue
            if emitted != fnode.extent_lba:
                raise AssertionError(f"File LBA drift for {fnode.name}: at {emitted}, expected {fnode.extent_lba}")
            if fnode.host_path is None:
                raise ValueError(f"Regular file node {fnode.name!r} missing host_path")

            remaining = fnode.size
            carry = bytearray()
            with open(fnode.host_path, "rb") as fh:
                while remaining > 0:
                    to_read = min(65536, remaining)
                    chunk = fh.read(to_read)
                    if not chunk:
                        raise IOError(
                            f"File {fnode.host_path} truncated during DMG streaming "
                            f"(missing {remaining} bytes)"
                        )
                    remaining -= len(chunk)
                    carry.extend(chunk)
                    while len(carry) >= ISO_SECTOR_SIZE:
                        yield bytes(carry[:ISO_SECTOR_SIZE])
                        del carry[:ISO_SECTOR_SIZE]
                        emitted += 1
            if carry:
                yield bytes(carry).ljust(ISO_SECTOR_SIZE, b"\x00")
                emitted += 1

        while emitted < self.total_iso_sectors:
            yield _ZERO_ISO_SECTOR
            emitted += 1


_VERSIONED_FRAMEWORK_CANONICAL_ENTRIES: tuple[str, ...] = (
    "Resources",
    "Helpers",
    "Libraries",
    "Headers",
    "Modules",
)


def _norm_rel_posix(raw: str, *, strip_prefix: str = "") -> str:
    cleaned = str(raw or "").replace("\\", "/").strip("/")
    while cleaned.startswith("./"):
        cleaned = cleaned[2:]
    if strip_prefix and cleaned.startswith(strip_prefix + "/"):
        cleaned = cleaned[len(strip_prefix) + 1 :]
    return cleaned


def plan_versioned_framework_virtual_symlinks(
    app_bundle: str | Path,
) -> tuple[list[VirtualSymlink], set[str]]:
    """Plan virtual POSIX symlinks & suppressed flattened duplicates for Versioned `.framework` bundles.

    Detects every `*.framework/Versions/<ver>` tree (preferring `A`, or a single non-`Current`
    version directory) and emits virtual POSIX symlinks (`Versions/Current -> <ver>`,
    `<Fw> -> Versions/Current/<Fw>`, `Resources -> Versions/Current/Resources`,
    `Helpers -> Versions/Current/Helpers`, `Libraries -> Versions/Current/Libraries`, etc.)
    without creating any symlink or NTFS reparse point on disk (`ReparsePoint == 0`).

    Delegates to `apple-cross-core framework-symlinks` when available, with an identical
    pure-Python fallback.
    """
    bundle_root = Path(app_bundle).resolve()
    if not bundle_root.is_dir():
        return ([], set())

    try:
        from src.rust_core import run_rust_framework_symlinks

        rust_res = run_rust_framework_symlinks(root_dir=bundle_root)
        if isinstance(rust_res, dict) and rust_res.get("ok") is True:
            links: list[VirtualSymlink] = []
            seen_rel: set[str] = set()
            for item in rust_res.get("symlinks") or []:
                if not isinstance(item, dict):
                    continue
                rp = _norm_rel_posix(str(item.get("rel_path") or ""), strip_prefix=bundle_root.name)
                tgt = str(item.get("target") or "").strip()
                if rp and tgt and rp not in seen_rel:
                    seen_rel.add(rp)
                    links.append(VirtualSymlink(rel_path=rp, target=tgt))
            suppressed = {
                _norm_rel_posix(str(s), strip_prefix=bundle_root.name)
                for s in (rust_res.get("suppressed_paths") or [])
                if _norm_rel_posix(str(s), strip_prefix=bundle_root.name)
            }
            links.sort(key=lambda v: v.rel_path)
            return (links, suppressed)
    except Exception:
        pass

    virtual_links: list[VirtualSymlink] = []
    suppressed_paths: set[str] = set()
    seen_rel: set[str] = set()

    for dirpath, dirnames, _filenames in os.walk(bundle_root, followlinks=False):
        dirnames.sort()
        cur = Path(dirpath)
        if cur.suffix.lower() != ".framework" or cur.is_symlink():
            continue
        versions_dir = cur / "Versions"
        if not versions_dir.is_dir() or versions_dir.is_symlink():
            continue

        candidate_vers = sorted(
            d.name
            for d in versions_dir.iterdir()
            if d.is_dir() and not d.is_symlink() and d.name != "Current"
        )
        if not candidate_vers:
            continue
        ver_name = "A" if "A" in candidate_vers else candidate_vers[0]
        ver_dir = versions_dir / ver_name
        fw_rel = cur.relative_to(bundle_root).as_posix()

        cur_link_rel = f"{fw_rel}/Versions/Current"
        if cur_link_rel not in seen_rel:
            seen_rel.add(cur_link_rel)
            virtual_links.append(VirtualSymlink(rel_path=cur_link_rel, target=ver_name))
        cur_on_disk = versions_dir / "Current"
        if (cur_on_disk.exists() or cur_on_disk.is_symlink()) and not cur_on_disk.is_symlink():
            suppressed_paths.add(cur_link_rel)

        leaf_candidates: list[str] = [cur.stem]
        for cname in _VERSIONED_FRAMEWORK_CANONICAL_ENTRIES:
            if cname not in leaf_candidates:
                leaf_candidates.append(cname)

        for leaf in leaf_candidates:
            target_in_ver = ver_dir / leaf
            if not (target_in_ver.exists() or target_in_ver.is_symlink()):
                continue
            leaf_rel = f"{fw_rel}/{leaf}"
            if leaf_rel not in seen_rel:
                seen_rel.add(leaf_rel)
                virtual_links.append(
                    VirtualSymlink(rel_path=leaf_rel, target=f"Versions/Current/{leaf}")
                )
            shallow_disk = cur / leaf
            if (shallow_disk.exists() or shallow_disk.is_symlink()) and not shallow_disk.is_symlink():
                suppressed_paths.add(leaf_rel)

    virtual_links.sort(key=lambda v: v.rel_path)
    return (virtual_links, suppressed_paths)


def _is_rel_suppressed(rel_posix: str, suppressed_set: set[str]) -> bool:
    if not suppressed_set:
        return False
    if rel_posix in suppressed_set:
        return True
    parts = rel_posix.split("/")
    for idx in range(1, len(parts)):
        if "/".join(parts[:idx]) in suppressed_set:
            return True
    return False


def build_app_filesystem_tree(
    app_bundle: Path,
    *,
    include_applications_symlink: bool = True,
    extra_symlinks: Sequence[VirtualSymlink] = (),
    restore_framework_symlinks: bool = True,
    suppressed_rel_paths: Iterable[str] = (),
    deterministic: bool = True,
    executable_predicate: Callable[[Path], bool] = is_executable_payload,
) -> _FsNode:
    """Scan a `.app` directory into an `_FsNode` tree with virtual symlinks & normalized POSIX modes."""
    if not app_bundle.is_dir():
        raise FileNotFoundError(f"Application bundle directory does not exist: {app_bundle}")

    bundle_root = app_bundle.resolve()
    planned_fw_links: list[VirtualSymlink] = []
    suppressed_set: set[str] = {
        _norm_rel_posix(p, strip_prefix=bundle_root.name)
        for p in suppressed_rel_paths
        if _norm_rel_posix(p, strip_prefix=bundle_root.name)
    }
    if restore_framework_symlinks:
        fw_links, fw_suppressed = plan_versioned_framework_virtual_symlinks(bundle_root)
        planned_fw_links.extend(fw_links)
        suppressed_set.update(fw_suppressed)

    next_inode = 1

    def _alloc_inode() -> int:
        nonlocal next_inode
        val = next_inode
        next_inode += 1
        return val

    def _mtime_for(path: Path) -> datetime.datetime:
        if deterministic:
            return _DETERMINISTIC_TIMESTAMP
        try:
            return datetime.datetime.fromtimestamp(path.lstat().st_mtime, tz=datetime.timezone.utc)
        except OSError:
            return _DETERMINISTIC_TIMESTAMP

    root = _FsNode(
        name="",
        is_dir=True,
        mode=stat.S_IFDIR | 0o755,
        inode=_alloc_inode(),
        mtime=_mtime_for(app_bundle),
    )

    def _scan_dir(host_dir: Path, parent_node: _FsNode) -> _FsNode:
        dir_node = _FsNode(
            name=host_dir.name,
            is_dir=True,
            host_path=host_dir,
            mode=stat.S_IFDIR | 0o755,
            inode=_alloc_inode(),
            mtime=_mtime_for(host_dir),
            parent=parent_node,
        )
        entries = sorted(os.scandir(host_dir), key=lambda e: e.name)
        for entry in entries:
            entry_path = Path(entry.path)
            try:
                rel_posix = entry_path.resolve().relative_to(bundle_root).as_posix() if not entry.is_symlink() else entry_path.relative_to(bundle_root).as_posix()
            except ValueError:
                rel_posix = ""
            if rel_posix and _is_rel_suppressed(rel_posix, suppressed_set):
                continue
            if entry.is_symlink():
                link_target = os.readlink(entry_path)
                dir_node.children.append(
                    _FsNode(
                        name=entry.name,
                        is_dir=False,
                        is_symlink=True,
                        symlink_target=link_target,
                        mode=stat.S_IFLNK | 0o777,
                        inode=_alloc_inode(),
                        mtime=_mtime_for(entry_path),
                        parent=dir_node,
                    )
                )
            elif entry.is_dir(follow_symlinks=False):
                dir_node.children.append(_scan_dir(entry_path, dir_node))
            elif entry.is_file(follow_symlinks=False):
                st = entry.stat(follow_symlinks=False)
                perm = 0o755 if executable_predicate(entry_path) else 0o644
                dir_node.children.append(
                    _FsNode(
                        name=entry.name,
                        is_dir=False,
                        host_path=entry_path,
                        size=st.st_size,
                        mode=stat.S_IFREG | perm,
                        inode=_alloc_inode(),
                        mtime=_mtime_for(entry_path),
                        parent=dir_node,
                    )
                )
        return dir_node

    root.children.append(_scan_dir(bundle_root, root))

    virtual_links: list[VirtualSymlink] = [
        VirtualSymlink(rel_path=f"{bundle_root.name}/{v.rel_path}", target=v.target)
        for v in planned_fw_links
    ]
    virtual_links.extend(extra_symlinks)
    if include_applications_symlink and not any(
        v.rel_path.strip("/") == "Applications" for v in virtual_links
    ):
        virtual_links.append(VirtualSymlink(rel_path="Applications", target="/Applications"))

    for vlink in virtual_links:
        parts = [p for p in vlink.rel_path.replace("\\", "/").strip("/").split("/") if p]
        if not parts:
            continue
        cur = root
        for intermediate in parts[:-1]:
            found = next((c for c in cur.children if c.is_dir and c.name == intermediate), None)
            if found is None:
                found = _FsNode(
                    name=intermediate,
                    is_dir=True,
                    mode=stat.S_IFDIR | 0o755,
                    inode=_alloc_inode(),
                    mtime=_DETERMINISTIC_TIMESTAMP,
                    parent=cur,
                )
                cur.children.append(found)
            cur = found
        leaf_name = parts[-1]
        cur.children = [c for c in cur.children if c.name != leaf_name]
        cur.children.append(
            _FsNode(
                name=leaf_name,
                is_dir=False,
                is_symlink=True,
                symlink_target=vlink.target,
                mode=stat.S_IFLNK | 0o777,
                inode=_alloc_inode(),
                mtime=_DETERMINISTIC_TIMESTAMP,
                parent=cur,
            )
        )

    return root


def _pack_mish_table(
    *,
    total_udif_sectors: int,
    uncompressed_crc32: int,
    runs: list[tuple[int, int, int, int, int, int]],
) -> bytes:
    """Pack a 204-byte big-endian `mish` (`BLKXTable`) header followed by 40-byte chunk descriptors."""
    num_runs = len(runs)
    checksum_bytes = _pack_udif_checksum(uncompressed_crc32)
    header = (
        struct.pack(
            ">4sIQQQII6I",
            MISH_MAGIC,
            MISH_VERSION,
            0,
            total_udif_sectors,
            0,
            DEFAULT_CHUNK_SECTORS + 8,
            num_runs,
            0,
            0,
            0,
            0,
            0,
            0,
        )
        + checksum_bytes
        + struct.pack(">I", num_runs)
    )
    if len(header) != MISH_HEADER_SIZE:
        raise AssertionError(f"mish header size must be 204 bytes, got {len(header)}")

    body = bytearray(header)
    for entry_type, comment, start_sec, sec_count, comp_off, comp_len in runs:
        body.extend(
            struct.pack(
                ">IIQQQQ",
                entry_type,
                comment,
                start_sec,
                sec_count,
                comp_off,
                comp_len,
            )
        )
    return bytes(body)


def _pack_koly_trailer(
    *,
    data_fork_length: int,
    data_fork_crc32: int,
    xml_offset: int,
    xml_length: int,
    master_crc32: int,
    total_udif_sectors: int,
    segment_uuid: uuid.UUID,
) -> bytes:
    """Pack the exact 512-byte big-endian UDIF v4 `koly` EOF trailer."""
    data_cksum = _pack_udif_checksum(data_fork_crc32)
    master_cksum = _pack_udif_checksum(master_crc32)

    trailer = (
        struct.pack(
            ">4sIIIQQQQQII16s",
            KOLY_MAGIC,
            KOLY_VERSION,
            KOLY_SIZE,
            UDIF_FLAGS_FLATTENED,
            0,
            0,
            data_fork_length,
            0,
            0,
            1,
            1,
            segment_uuid.bytes,
        )
        + data_cksum
        + struct.pack(">QQ", xml_offset, xml_length)
        + (b"\x00" * 120)
        + master_cksum
        + struct.pack(">IQ12s", UDIF_IMAGE_TYPE_DEVICE, total_udif_sectors, b"\x00" * 12)
    )
    if len(trailer) != KOLY_SIZE:
        raise AssertionError(f"koly trailer must be 512 bytes, got {len(trailer)}")
    return trailer


def create_udzo_dmg(
    app_bundle: str | Path,
    output_dmg: str | Path,
    *,
    volume_name: str = "",
    compression_level: int = 6,
    include_applications_symlink: bool = True,
    extra_symlinks: Sequence[VirtualSymlink] = (),
    restore_framework_symlinks: bool = True,
    deterministic: bool = True,
) -> Path:
    """Create a compressed Apple UDIF `UDZO` `.dmg` purely in Python with zero external tools."""
    bundle_path = Path(app_bundle)
    if not bundle_path.is_dir():
        raise FileNotFoundError(f"Application bundle directory does not exist: {app_bundle}")
    out_path = Path(output_dmg)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    vol_title = (volume_name.strip() or bundle_path.stem)[:27] or "Application"
    if os.environ.get("APPLE_CROSS_DMG_PACK", "1").strip() != "0":
        try:
            from src.rust_core import run_rust_dmg_pack

            _dmg_res = run_rust_dmg_pack(
                app_bundle=bundle_path,
                output_dmg=out_path,
                volume_name=vol_title,
                level=compression_level,
                include_applications_symlink=include_applications_symlink,
                restore_framework_symlinks=restore_framework_symlinks,
                extra_symlinks=extra_symlinks,
                deterministic=deterministic,
            )
            if isinstance(_dmg_res, dict) and _dmg_res.get("ok") is True and out_path.is_file():
                return out_path
        except Exception:
            pass
    ts = _DETERMINISTIC_TIMESTAMP if deterministic else datetime.datetime.now(datetime.timezone.utc)
    seg_uuid = _DETERMINISTIC_SEGMENT_UUID if deterministic else uuid.uuid4()

    root_tree = build_app_filesystem_tree(
        bundle_path,
        include_applications_symlink=include_applications_symlink,
        extra_symlinks=extra_symlinks,
        restore_framework_symlinks=restore_framework_symlinks,
        deterministic=deterministic,
    )
    iso_image = IsoRockRidgeImage(volume_name=vol_title, root_node=root_tree, timestamp=ts)
    total_udif_sectors = iso_image.total_iso_sectors * ISO_TO_UDIF_SECTORS

    try:
        from src.rust_core import get_rust_core_binary, run_rust_udzo_compress

        _rc_bin = get_rust_core_binary()
        if _rc_bin is not None:
            _tmp_iso = out_path.with_name(f".{out_path.name}.{os.getpid()}.raw.iso")
            try:
                with open(_tmp_iso, "wb") as _raw_fh:
                    _chunk_buf = bytearray()
                    for _iso_sec in iso_image.iter_iso_sectors():
                        _chunk_buf.extend(_iso_sec)
                        if len(_chunk_buf) >= 2 * 1024 * 1024:
                            _raw_fh.write(_chunk_buf)
                            _chunk_buf.clear()
                    if _chunk_buf:
                        _raw_fh.write(_chunk_buf)
                _u_res = run_rust_udzo_compress(
                    input_image=_tmp_iso,
                    output_dmg=out_path,
                    volume_name=vol_title,
                    level=compression_level,
                    deterministic=deterministic,
                    binary=_rc_bin,
                )
                if isinstance(_u_res, dict) and _u_res.get("ok") is True and out_path.is_file():
                    return out_path
            finally:
                _tmp_iso.unlink(missing_ok=True)
    except Exception:
        pass

    chunk_byte_target = DEFAULT_CHUNK_SECTORS * UDIF_SECTOR_SIZE  # 1 MiB
    runs: list[tuple[int, int, int, int, int, int]] = []
    uncompressed_crc = 0
    data_fork_crc = 0
    data_fork_offset = 0
    cur_udif_sector = 0

    with open(out_path, "wb") as out_fh:
        data_buf = bytearray()
        pending_zero_iso_count = 0

        def _flush_data_buf() -> None:
            nonlocal uncompressed_crc, data_fork_crc, data_fork_offset, cur_udif_sector
            if not data_buf:
                return
            raw_bytes = bytes(data_buf)
            data_buf.clear()
            sec_count = len(raw_bytes) // UDIF_SECTOR_SIZE
            uncompressed_crc = zlib.crc32(raw_bytes, uncompressed_crc) & 0xFFFFFFFF
            compressed = zlib.compress(raw_bytes, level=compression_level)
            out_fh.write(compressed)
            data_fork_crc = zlib.crc32(compressed, data_fork_crc) & 0xFFFFFFFF
            runs.append(
                (BLKX_ZLIB, 0, cur_udif_sector, sec_count, data_fork_offset, len(compressed))
            )
            data_fork_offset += len(compressed)
            cur_udif_sector += sec_count

        def _emit_zero_iso_run(iso_count: int) -> None:
            nonlocal uncompressed_crc, cur_udif_sector
            if iso_count <= 0:
                return
            udif_sec_count = iso_count * ISO_TO_UDIF_SECTORS
            uncompressed_crc = _crc32_zeros(uncompressed_crc, iso_count * ISO_SECTOR_SIZE)
            runs.append((BLKX_ZERO_FILL, 0, cur_udif_sector, udif_sec_count, data_fork_offset, 0))
            cur_udif_sector += udif_sec_count

        def _drain_pending_zeros() -> None:
            nonlocal pending_zero_iso_count
            if pending_zero_iso_count == 0:
                return
            cnt = pending_zero_iso_count
            pending_zero_iso_count = 0
            if cnt >= MIN_SPARSE_ZERO_ISO_SECTORS:
                _flush_data_buf()
                _emit_zero_iso_run(cnt)
            else:
                for _ in range(cnt):
                    data_buf.extend(_ZERO_ISO_SECTOR)
                    if len(data_buf) >= chunk_byte_target:
                        _flush_data_buf()

        for iso_sec in iso_image.iter_iso_sectors():
            if iso_sec == _ZERO_ISO_SECTOR:
                pending_zero_iso_count += 1
            else:
                _drain_pending_zeros()
                data_buf.extend(iso_sec)
                if len(data_buf) >= chunk_byte_target:
                    _flush_data_buf()

        _drain_pending_zeros()
        _flush_data_buf()

        if data_fork_offset == 0 and runs:
            first_type, first_c, first_start, first_cnt, _, _ = runs[0]
            if first_type == BLKX_ZERO_FILL:
                comp_cnt = min(first_cnt, DEFAULT_CHUNK_SECTORS)
                compressed_zero = zlib.compress(
                    b"\x00" * (comp_cnt * UDIF_SECTOR_SIZE), level=compression_level
                )
                out_fh.write(compressed_zero)
                data_fork_crc = zlib.crc32(compressed_zero, 0) & 0xFFFFFFFF
                data_fork_offset = len(compressed_zero)
                runs[0] = (BLKX_ZLIB, first_c, first_start, comp_cnt, 0, data_fork_offset)
                if first_cnt > comp_cnt:
                    runs.insert(
                        1,
                        (
                            BLKX_ZERO_FILL,
                            0,
                            first_start + comp_cnt,
                            first_cnt - comp_cnt,
                            data_fork_offset,
                            0,
                        ),
                    )

        if cur_udif_sector != total_udif_sectors:
            raise AssertionError(
                f"UDIF sector count mismatch: flushed {cur_udif_sector}, expected {total_udif_sectors}"
            )

        runs.append((BLKX_TERMINATOR, 0, total_udif_sectors, 0, data_fork_offset, 0))

        mish_blob = _pack_mish_table(
            total_udif_sectors=total_udif_sectors,
            uncompressed_crc32=uncompressed_crc,
            runs=runs,
        )
        master_crc = zlib.crc32(struct.pack(">I", uncompressed_crc)) & 0xFFFFFFFF

        plist_dict: dict[str, Any] = {
            "resource-fork": {
                "blkx": [
                    {
                        "Attributes": "0x0050",
                        "CFName": f"{vol_title} (ISO9660 : 0)",
                        "Data": mish_blob,
                        "ID": "-1",
                        "Name": f"{vol_title} (ISO9660 : 0)",
                    }
                ],
                "plst": [
                    {
                        "Attributes": "0x0050",
                        "Data": b"\x00" * 512,
                        "ID": "0",
                        "Name": "",
                    }
                ],
            }
        }
        xml_bytes = plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True)
        xml_offset = data_fork_offset
        out_fh.write(xml_bytes)

        koly = _pack_koly_trailer(
            data_fork_length=data_fork_offset,
            data_fork_crc32=data_fork_crc,
            xml_offset=xml_offset,
            xml_length=len(xml_bytes),
            master_crc32=master_crc,
            total_udif_sectors=total_udif_sectors,
            segment_uuid=seg_uuid,
        )
        out_fh.write(koly)

    return out_path


class _UdzoVirtualBlockReader:
    """Bounded-memory random-access sector reader over UDIF `mish` (`UDZO` / sparse / raw) runs."""

    def __init__(
        self,
        dmg_bytes: bytes,
        runs: list[tuple[int, int, int, int, int, int]],
        total_sectors: int,
    ) -> None:
        self._dmg = dmg_bytes
        self._runs = [r for r in runs if r[0] not in (BLKX_TERMINATOR, BLKX_COMMENT) and r[3] > 0]
        self._total_sectors = total_sectors
        self._cache: dict[int, bytes] = {}

    def _decode_non_zero_run(self, run_idx: int) -> bytes:
        if run_idx in self._cache:
            return self._cache[run_idx]
        etype, _c, _start, scount, coff, clen = self._runs[run_idx]
        expected_len = scount * UDIF_SECTOR_SIZE
        if etype == BLKX_RAW:
            raw = self._dmg[coff : coff + clen]
        elif etype == BLKX_ZLIB:
            try:
                raw = zlib.decompress(self._dmg[coff : coff + clen])
            except zlib.error as exc:
                raise UdzoFormatError(f"Failed to decompress UDZO zlib run #{run_idx}: {exc}") from exc
        else:
            raise UdzoFormatError(f"Unsupported UDIF blkx run entry type 0x{etype:08x}")

        if len(raw) != expected_len:
            raise UdzoFormatError(
                f"UDZO run #{run_idx} decoded length mismatch: got {len(raw)}, expected {expected_len}"
            )
        if len(self._cache) >= 16:
            self._cache.pop(next(iter(self._cache)))
        self._cache[run_idx] = raw
        return raw

    def compute_uncompressed_crc32(self) -> int:
        crc = 0
        for idx, (etype, _c, _start, scount, _co, _cl) in enumerate(self._runs):
            if etype in (BLKX_ZERO_FILL, BLKX_FREE):
                crc = _crc32_zeros(crc, scount * UDIF_SECTOR_SIZE)
            else:
                decoded = self._decode_non_zero_run(idx)
                crc = zlib.crc32(decoded, crc) & 0xFFFFFFFF
        return crc

    def read_bytes(self, byte_offset: int, length: int) -> bytes:
        if length == 0:
            return b""
        limit = self._total_sectors * UDIF_SECTOR_SIZE
        if byte_offset < 0 or byte_offset + length > limit:
            raise UdzoFormatError(
                f"Virtual disk read out of range: {byte_offset}..{byte_offset + length} > {limit}"
            )
        out = bytearray()
        cur_off = byte_offset
        rem = length
        for idx, (etype, _c, start_sec, sec_cnt, _co, _cl) in enumerate(self._runs):
            run_byte_start = start_sec * UDIF_SECTOR_SIZE
            run_byte_end = (start_sec + sec_cnt) * UDIF_SECTOR_SIZE
            if run_byte_end <= cur_off:
                continue
            if run_byte_start >= cur_off + rem:
                break
            take = min(rem, run_byte_end - cur_off)
            if etype in (BLKX_ZERO_FILL, BLKX_FREE):
                out.extend(b"\x00" * take)
            else:
                decoded = self._decode_non_zero_run(idx)
                rel_start = cur_off - run_byte_start
                out.extend(decoded[rel_start : rel_start + take])
            cur_off += take
            rem -= take
            if rem == 0:
                break
        if rem != 0:
            raise UdzoFormatError(f"Unmapped sector gap while reading {length} bytes at {byte_offset}")
        return bytes(out)

    def read_iso_sector(self, lba: int) -> bytes:
        return self.read_bytes(lba * ISO_SECTOR_SIZE, ISO_SECTOR_SIZE)


def _parse_susp_chain(
    reader: _UdzoVirtualBlockReader, inline_sua: bytes
) -> list[tuple[bytes, int, bytes]]:
    """Parse inline SUSP/RRIP entries and follow any `CE` Continuation Area chains."""
    entries: list[tuple[bytes, int, bytes]] = []
    queue: list[bytes] = [inline_sua]
    hops = 0
    while queue:
        buf = queue.pop(0)
        pos = 0
        while pos + 4 <= len(buf):
            sig = buf[pos : pos + 2]
            if sig == b"\x00\x00":
                break
            elen = buf[pos + 2]
            ever = buf[pos + 3]
            if elen < 4 or pos + elen > len(buf):
                raise UdzoFormatError(f"Malformed SUSP entry {sig!r} (length={elen}) at SUA offset {pos}")
            edata = buf[pos + 4 : pos + elen]
            pos += elen
            if sig == b"ST":
                break
            if sig == b"CE":
                if len(edata) < 24:
                    raise UdzoFormatError("Truncated SUSP CE entry")
                hops += 1
                if hops > 32:
                    raise UdzoFormatError("Excessive SUSP CE continuation hops (>32)")
                ce_lba = struct.unpack_from("<I", edata, 0)[0]
                ce_off = struct.unpack_from("<I", edata, 8)[0]
                ce_len = struct.unpack_from("<I", edata, 16)[0]
                queue.append(reader.read_bytes(ce_lba * ISO_SECTOR_SIZE + ce_off, ce_len))
            else:
                entries.append((sig, ever, edata))
    return entries


def _decode_rrip_sl(sl_payloads: list[tuple[int, bytes]]) -> str:
    """Reconstruct a POSIX symlink target string from one or more Rock Ridge `SL` entries."""
    parts: list[str] = []
    leading_root = False
    carry = bytearray()

    for _sl_flags, data in sl_payloads:
        pos = 0
        while pos + 2 <= len(data):
            cflags = data[pos]
            clen = data[pos + 1]
            if pos + 2 + clen > len(data):
                raise UdzoFormatError("Truncated Rock Ridge SL component record")
            cdata = data[pos + 2 : pos + 2 + clen]
            pos += 2 + clen

            if cflags & 0x08:
                leading_root = True
            elif cflags & 0x02:
                parts.append(".")
            elif cflags & 0x04:
                parts.append("..")
            else:
                carry.extend(cdata)
                if not (cflags & 0x01):
                    parts.append(carry.decode("utf-8"))
                    carry.clear()

    if carry:
        parts.append(carry.decode("utf-8"))

    joined = "/".join(parts)
    if leading_root:
        return "/" + joined
    return joined


def verify_udzo_payload(
    dmg_path: str | Path,
    *,
    expect_applications_symlink: bool = True,
    expected_app_name: str | None = None,
    require_executable_macho: bool = True,
) -> UdzoPayloadVerificationResult:
    """Decompress and audit a UDIF `UDZO` `.dmg` and its inner Rock Ridge filesystem in pure Python."""
    path = Path(dmg_path)
    if not path.is_file():
        raise UdzoFormatError(f"DMG file does not exist: {path}")
    dmg_bytes = path.read_bytes()
    file_size = len(dmg_bytes)
    if file_size < KOLY_SIZE:
        raise UdzoFormatError(f"{path}: file too small ({file_size} B) for 512-byte koly trailer")

    trailer = dmg_bytes[file_size - KOLY_SIZE :]
    if trailer[:4] != KOLY_MAGIC:
        raise UdzoFormatError(f"{path}: invalid koly magic {trailer[:4]!r}")

    version, hdr_size, _flags = struct.unpack_from(">III", trailer, 4)
    if version != KOLY_VERSION or hdr_size != KOLY_SIZE:
        raise UdzoFormatError(f"{path}: invalid koly version/size ({version}, {hdr_size})")

    _run_off, data_off, data_len = struct.unpack_from(">QQQ", trailer, 16)
    df_ck_type, df_ck_bits, df_expected_crc = struct.unpack_from(">III", trailer, 80)
    xml_off, xml_len = struct.unpack_from(">QQ", trailer, 216)
    ms_ck_type, ms_ck_bits, ms_expected_crc = struct.unpack_from(">III", trailer, 352)
    sector_count = struct.unpack_from(">Q", trailer, 492)[0]

    payload_limit = file_size - KOLY_SIZE
    if data_len == 0 or data_off + data_len > payload_limit:
        raise UdzoFormatError(f"{path}: invalid DataFork bounds ({data_off}..{data_off + data_len})")
    if xml_len == 0 or xml_off + xml_len > payload_limit or xml_off < data_off + data_len:
        raise UdzoFormatError(f"{path}: invalid or overlapping XML bounds ({xml_off}..{xml_off + xml_len})")

    if df_ck_type == UDIF_CHECKSUM_TYPE_CRC32 and df_ck_bits == 32:
        actual_df_crc = zlib.crc32(dmg_bytes[data_off : data_off + data_len]) & 0xFFFFFFFF
        if actual_df_crc != df_expected_crc:
            raise UdzoFormatError(
                f"{path}: DataFork CRC-32 mismatch: got 0x{actual_df_crc:08x}, expected 0x{df_expected_crc:08x}"
            )
    else:
        actual_df_crc = 0

    try:
        plist_obj = plistlib.loads(dmg_bytes[xml_off : xml_off + xml_len])
    except Exception as exc:
        raise UdzoFormatError(f"{path}: malformed UDIF XML plist: {exc}") from exc

    blkx_list = (plist_obj.get("resource-fork") or {}).get("blkx") or []
    if not blkx_list:
        raise UdzoFormatError(f"{path}: UDIF XML plist missing resource-fork.blkx entries")

    part_crc_buf = bytearray()
    primary_runs: list[tuple[int, int, int, int, int, int]] = []
    primary_sec_count = 0
    primary_expected_crc = 0
    zlib_chunks = 0
    zero_chunks = 0

    for idx, blkx_entry in enumerate(blkx_list):
        mish = blkx_entry.get("Data")
        if not isinstance(mish, (bytes, bytearray)) or len(mish) < MISH_HEADER_SIZE:
            raise UdzoFormatError(f"{path}: blkx[{idx}] missing 204-byte mish data")
        if mish[:4] != MISH_MAGIC:
            raise UdzoFormatError(f"{path}: blkx[{idx}] invalid mish magic {mish[:4]!r}")

        m_ver = struct.unpack_from(">I", mish, 4)[0]
        m_start_sec, m_sec_cnt = struct.unpack_from(">QQ", mish, 8)
        m_ck_type, m_ck_bits, m_crc = struct.unpack_from(">III", mish, 64)
        num_entries = struct.unpack_from(">I", mish, 200)[0]
        if m_ver != MISH_VERSION:
            raise UdzoFormatError(f"{path}: unsupported mish version {m_ver}")
        if len(mish) < MISH_HEADER_SIZE + num_entries * MISH_ENTRY_SIZE:
            raise UdzoFormatError(f"{path}: truncated mish chunk array in blkx[{idx}]")

        if m_ck_type == UDIF_CHECKSUM_TYPE_CRC32 and m_ck_bits == 32:
            part_crc_buf.extend(struct.pack(">I", m_crc))

        runs: list[tuple[int, int, int, int, int, int]] = []
        for r_i in range(num_entries):
            off = MISH_HEADER_SIZE + r_i * MISH_ENTRY_SIZE
            run_tuple = struct.unpack_from(">IIQQQQ", mish, off)
            runs.append(run_tuple)
            if run_tuple[0] == BLKX_ZLIB:
                zlib_chunks += 1
            elif run_tuple[0] in (BLKX_ZERO_FILL, BLKX_FREE):
                zero_chunks += 1

        if m_sec_cnt > primary_sec_count:
            primary_runs = runs
            primary_sec_count = m_sec_cnt + m_start_sec
            primary_expected_crc = m_crc if (m_ck_type == UDIF_CHECKSUM_TYPE_CRC32) else 0

    if ms_ck_type == UDIF_CHECKSUM_TYPE_CRC32 and ms_ck_bits == 32 and part_crc_buf:
        actual_master_crc = zlib.crc32(bytes(part_crc_buf)) & 0xFFFFFFFF
        if actual_master_crc != ms_expected_crc:
            raise UdzoFormatError(
                f"{path}: MasterChecksum CRC-32 mismatch: "
                f"got 0x{actual_master_crc:08x}, expected 0x{ms_expected_crc:08x}"
            )
    else:
        actual_master_crc = 0

    reader = _UdzoVirtualBlockReader(dmg_bytes, primary_runs, primary_sec_count)
    calc_part_crc = reader.compute_uncompressed_crc32()
    if primary_expected_crc and calc_part_crc != primary_expected_crc:
        raise UdzoFormatError(
            f"{path}: mish uncompressed partition CRC-32 mismatch: "
            f"got 0x{calc_part_crc:08x}, expected 0x{primary_expected_crc:08x}"
        )

    pvd = reader.read_iso_sector(16)
    if pvd[0] != 0x01 or pvd[1:6] != b"CD001":
        raise UdzoFormatError(f"{path}: missing ISO 9660 Primary Volume Descriptor at LBA 16")
    vol_id = pvd[40:72].decode("ascii", errors="replace").strip()
    root_rec = pvd[156:190]
    root_lba = struct.unpack_from("<I", root_rec, 2)[0]
    root_len = struct.unpack_from("<I", root_rec, 10)[0]

    entries_map: dict[str, RockRidgeEntryInfo] = {}
    sp_verified = False
    er_verified = False

    def _walk_dir(dir_lba: int, dir_byte_len: int, prefix: str, *, is_root: bool) -> None:
        nonlocal sp_verified, er_verified
        num_secs = max(1, (dir_byte_len + ISO_SECTOR_SIZE - 1) // ISO_SECTOR_SIZE)
        for s_idx in range(num_secs):
            sec = reader.read_iso_sector(dir_lba + s_idx)
            pos = 0
            while pos < ISO_SECTOR_SIZE:
                rec_len = sec[pos]
                if rec_len == 0:
                    break
                if pos + rec_len > ISO_SECTOR_SIZE or rec_len < 34:
                    raise UdzoFormatError(f"Malformed ISO directory record at LBA {dir_lba + s_idx}+{pos}")
                rec = sec[pos : pos + rec_len]
                pos += rec_len

                ext_lba = struct.unpack_from("<I", rec, 2)[0]
                d_len = struct.unpack_from("<I", rec, 10)[0]
                flags = rec[25]
                fi_len = rec[32]
                fi_bytes = rec[33 : 33 + fi_len]
                sua_off = 33 + fi_len + ((fi_len + 1) % 2)
                inline_sua = rec[sua_off:]

                susp = _parse_susp_chain(reader, inline_sua)
                if is_root and fi_bytes == b"\x00":
                    for sig, _ver, edata in susp:
                        if sig == b"SP" and len(edata) >= 2 and edata[:2] == b"\xbe\xef":
                            sp_verified = True
                        elif sig == b"ER" and _RRIP_EXT_ID in edata:
                            er_verified = True

                if fi_bytes in (b"\x00", b"\x01"):
                    continue

                px_mode: int | None = None
                px_ino = 0
                nm_buf = bytearray()
                sl_records: list[tuple[int, bytes]] = []

                for sig, _ver, edata in susp:
                    if sig == b"PX" and len(edata) >= 32:
                        px_mode = struct.unpack_from("<I", edata, 0)[0]
                        if len(edata) >= 40:
                            px_ino = struct.unpack_from("<I", edata, 32)[0]
                    elif sig == b"NM" and len(edata) >= 1:
                        nm_flags = edata[0]
                        if not (nm_flags & 0x06):
                            nm_buf.extend(edata[1:])
                    elif sig == b"SL" and len(edata) >= 1:
                        sl_records.append((edata[0], edata[1:]))

                if px_mode is None:
                    raise UdzoFormatError(f"Directory entry {fi_bytes!r} missing Rock Ridge PX attributes")
                name = (
                    nm_buf.decode("utf-8")
                    if nm_buf
                    else fi_bytes.decode("ascii", errors="replace").split(";")[0]
                )
                full_path = f"{prefix}/{name}" if prefix else f"/{name}"
                is_dir_entry = bool(flags & 0x02) or stat.S_ISDIR(px_mode)
                is_sym_entry = stat.S_ISLNK(px_mode)
                sym_target = _decode_rrip_sl(sl_records) if (is_sym_entry or sl_records) else ""

                info = RockRidgeEntryInfo(
                    path=full_path,
                    mode=px_mode,
                    size=d_len,
                    inode=px_ino,
                    is_dir=is_dir_entry,
                    is_symlink=is_sym_entry,
                    symlink_target=sym_target,
                    extent_lba=ext_lba,
                )
                entries_map[full_path] = info

                if is_dir_entry and not is_sym_entry:
                    _walk_dir(ext_lba, d_len, full_path, is_root=False)

    _walk_dir(root_lba, root_len, "", is_root=True)

    if not sp_verified or not er_verified:
        raise UdzoFormatError(f"{path}: Rock Ridge SUSP SP(0xBEEF)/ER(RRIP_1991A) handshake missing on root '.'")

    if expect_applications_symlink:
        apps_entry = entries_map.get("/Applications")
        if apps_entry is None or not apps_entry.is_symlink or apps_entry.symlink_target != "/Applications":
            raise UdzoFormatError(
                f"{path}: missing or invalid /Applications symlink inside DMG (got {apps_entry!r})"
            )

    top_apps = [e for p, e in entries_map.items() if p.count("/") == 1 and p.endswith(".app") and e.is_dir]
    if expected_app_name:
        want = f"/{expected_app_name}" if not expected_app_name.startswith("/") else expected_app_name
        if not want.endswith(".app"):
            want += ".app"
        if want not in entries_map:
            raise UdzoFormatError(
                f"{path}: expected bundle {want!r} not found in DMG (found {[a.path for a in top_apps]})"
            )

    if require_executable_macho:
        for entry in entries_map.values():
            if entry.is_dir or entry.is_symlink or entry.size < 4:
                continue
            head4 = reader.read_bytes(entry.extent_lba * ISO_SECTOR_SIZE, 4)
            if head4 in MACHO_MAGICS:
                perm = entry.mode & 0o777
                if perm != 0o755:
                    raise UdzoFormatError(
                        f"{path}: Mach-O binary {entry.path!r} inside DMG has mode 0o{perm:03o} (expected 0o755)"
                    )

        for app_entry in top_apps:
            plist_entry = entries_map.get(f"{app_entry.path}/Contents/Info.plist")
            if plist_entry is not None and plist_entry.size > 0:
                plist_raw = reader.read_bytes(plist_entry.extent_lba * ISO_SECTOR_SIZE, plist_entry.size)
                info_dict = plistlib.loads(plist_raw)
                exe_name = str(info_dict.get("CFBundleExecutable") or "").strip()
                if exe_name:
                    exe_entry = entries_map.get(f"{app_entry.path}/Contents/MacOS/{exe_name}")
                    if exe_entry is None:
                        raise UdzoFormatError(
                            f"{path}: CFBundleExecutable {exe_name!r} missing under {app_entry.path}/Contents/MacOS/"
                        )
                    if (exe_entry.mode & 0o777) != 0o755:
                        raise UdzoFormatError(
                            f"{path}: main executable {exe_entry.path!r} lacks 0o755 permission "
                            f"(got 0o{exe_entry.mode & 0o777:03o})"
                        )

    return UdzoPayloadVerificationResult(
        path=path,
        file_size=file_size,
        uncompressed_bytes=primary_sec_count * UDIF_SECTOR_SIZE,
        sector_count=sector_count,
        chunk_count=len(reader._runs),
        zlib_chunks=zlib_chunks,
        zero_chunks=zero_chunks,
        data_fork_crc32=actual_df_crc,
        partition_crc32=calc_part_crc,
        master_crc32=actual_master_crc,
        volume_id=vol_id,
        entries=entries_map,
    )


def compress_raw_image_to_udzo(
    input_image: str | Path,
    output_dmg: str | Path,
    *,
    volume_name: str = "disk",
    compression_level: int = 6,
    deterministic: bool = True,
) -> Path:
    """Wrap an existing raw ISO/HFS+ disk image into a sparse + zlib UDIF v4 `UDZO` `.dmg`.

    Provides drop-in CLI compatibility with `libdmg-hfsplus` (`dmg <in.iso> <out.dmg>`)
    using pure Python stdlib (`0x00000000` sparse zero runs + `0x80000005` zlib 1 MiB chunks).
    """
    in_path = Path(input_image)
    if not in_path.is_file():
        raise FileNotFoundError(f"Input raw disk image does not exist: {in_path}")
    out_path = Path(output_dmg)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    vol_title = (volume_name.strip() or in_path.stem)[:27] or "disk"
    try:
        from src.rust_core import get_rust_core_binary, run_rust_udzo_compress

        _rc_bin = get_rust_core_binary()
        if _rc_bin is not None:
            _u_res = run_rust_udzo_compress(
                input_image=in_path,
                output_dmg=out_path,
                volume_name=vol_title,
                level=compression_level,
                deterministic=deterministic,
                binary=_rc_bin,
            )
            if isinstance(_u_res, dict) and _u_res.get("ok") is True and out_path.is_file():
                return out_path
    except Exception:
        pass

    seg_uuid = _DETERMINISTIC_SEGMENT_UUID if deterministic else uuid.uuid4()

    raw_size = in_path.stat().st_size
    padded_size = ((raw_size + ISO_SECTOR_SIZE - 1) // ISO_SECTOR_SIZE) * ISO_SECTOR_SIZE
    if padded_size == 0:
        padded_size = ISO_SECTOR_SIZE
    total_iso_sectors = padded_size // ISO_SECTOR_SIZE
    total_udif_sectors = total_iso_sectors * ISO_TO_UDIF_SECTORS

    def _iter_raw_iso_sectors() -> Iterator[bytes]:
        emitted = 0
        with open(in_path, "rb") as fh:
            while True:
                buf = fh.read(ISO_SECTOR_SIZE)
                if not buf:
                    break
                if len(buf) < ISO_SECTOR_SIZE:
                    buf = buf.ljust(ISO_SECTOR_SIZE, b"\x00")
                yield buf
                emitted += 1
        while emitted < total_iso_sectors:
            yield _ZERO_ISO_SECTOR
            emitted += 1

    chunk_byte_target = DEFAULT_CHUNK_SECTORS * UDIF_SECTOR_SIZE
    runs: list[tuple[int, int, int, int, int, int]] = []
    uncompressed_crc = 0
    data_fork_crc = 0
    data_fork_offset = 0
    cur_udif_sector = 0

    with open(out_path, "wb") as out_fh:
        data_buf = bytearray()
        pending_zero_iso_count = 0

        def _flush_buf() -> None:
            nonlocal uncompressed_crc, data_fork_crc, data_fork_offset, cur_udif_sector
            if not data_buf:
                return
            raw_bytes = bytes(data_buf)
            data_buf.clear()
            sec_cnt = len(raw_bytes) // UDIF_SECTOR_SIZE
            uncompressed_crc = zlib.crc32(raw_bytes, uncompressed_crc) & 0xFFFFFFFF
            comp = zlib.compress(raw_bytes, level=compression_level)
            out_fh.write(comp)
            data_fork_crc = zlib.crc32(comp, data_fork_crc) & 0xFFFFFFFF
            runs.append((BLKX_ZLIB, 0, cur_udif_sector, sec_cnt, data_fork_offset, len(comp)))
            data_fork_offset += len(comp)
            cur_udif_sector += sec_cnt

        def _emit_zeros(iso_cnt: int) -> None:
            nonlocal uncompressed_crc, cur_udif_sector
            if iso_cnt <= 0:
                return
            udif_cnt = iso_cnt * ISO_TO_UDIF_SECTORS
            uncompressed_crc = _crc32_zeros(uncompressed_crc, iso_cnt * ISO_SECTOR_SIZE)
            runs.append((BLKX_ZERO_FILL, 0, cur_udif_sector, udif_cnt, data_fork_offset, 0))
            cur_udif_sector += udif_cnt

        def _drain_zeros() -> None:
            nonlocal pending_zero_iso_count
            if pending_zero_iso_count == 0:
                return
            cnt = pending_zero_iso_count
            pending_zero_iso_count = 0
            if cnt >= MIN_SPARSE_ZERO_ISO_SECTORS:
                _flush_buf()
                _emit_zeros(cnt)
            else:
                for _ in range(cnt):
                    data_buf.extend(_ZERO_ISO_SECTOR)
                    if len(data_buf) >= chunk_byte_target:
                        _flush_buf()

        for sec in _iter_raw_iso_sectors():
            if sec == _ZERO_ISO_SECTOR:
                pending_zero_iso_count += 1
            else:
                _drain_zeros()
                data_buf.extend(sec)
                if len(data_buf) >= chunk_byte_target:
                    _flush_buf()

        _drain_zeros()
        _flush_buf()

        if data_fork_offset == 0 and runs:
            ft, fc, fs, fcnt, _, _ = runs[0]
            if ft == BLKX_ZERO_FILL:
                comp_cnt = min(fcnt, DEFAULT_CHUNK_SECTORS)
                comp_z = zlib.compress(b"\x00" * (comp_cnt * UDIF_SECTOR_SIZE), level=compression_level)
                out_fh.write(comp_z)
                data_fork_crc = zlib.crc32(comp_z, 0) & 0xFFFFFFFF
                data_fork_offset = len(comp_z)
                runs[0] = (BLKX_ZLIB, fc, fs, comp_cnt, 0, data_fork_offset)
                if fcnt > comp_cnt:
                    runs.insert(
                        1,
                        (
                            BLKX_ZERO_FILL,
                            0,
                            fs + comp_cnt,
                            fcnt - comp_cnt,
                            data_fork_offset,
                            0,
                        ),
                    )

        runs.append((BLKX_TERMINATOR, 0, total_udif_sectors, 0, data_fork_offset, 0))
        mish_blob = _pack_mish_table(
            total_udif_sectors=total_udif_sectors,
            uncompressed_crc32=uncompressed_crc,
            runs=runs,
        )
        master_crc = zlib.crc32(struct.pack(">I", uncompressed_crc)) & 0xFFFFFFFF
        plist_dict: dict[str, Any] = {
            "resource-fork": {
                "blkx": [
                    {
                        "Attributes": "0x0050",
                        "CFName": f"{vol_title} (ISO9660 : 0)",
                        "Data": mish_blob,
                        "ID": "-1",
                        "Name": f"{vol_title} (ISO9660 : 0)",
                    }
                ],
                "plst": [
                    {
                        "Attributes": "0x0050",
                        "Data": b"\x00" * 512,
                        "ID": "0",
                        "Name": "",
                    }
                ],
            }
        }
        xml_bytes = plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True)
        out_fh.write(xml_bytes)
        koly = _pack_koly_trailer(
            data_fork_length=data_fork_offset,
            data_fork_crc32=data_fork_crc,
            xml_offset=data_fork_offset,
            xml_length=len(xml_bytes),
            master_crc32=master_crc,
            total_udif_sectors=total_udif_sectors,
            segment_uuid=seg_uuid,
        )
        out_fh.write(koly)

    return out_path


def pack_macos_zip_with_virtual_symlinks(
    app_bundle: str | Path,
    output_zip: str | Path,
    *,
    restore_framework_symlinks: bool = True,
    deterministic: bool = True,
    compression_level: int = 6,
) -> dict[str, Any]:
    """Pack a macOS `.app` into a `.zip` restoring Versioned `.framework` POSIX symlinks (`0o120777`)
    and Mach-O `0o100755` executable bits entirely in memory (Windows NTFS `ReparsePoint == 0`).

    Delegates to `apple-cross-core zip-pack` when available, with an identical pure-Python fallback.
    """
    bundle_root = Path(app_bundle).resolve()
    if not bundle_root.is_dir():
        raise FileNotFoundError(f"Application bundle directory does not exist: {bundle_root}")
    out_zip = Path(output_zip)
    out_zip.parent.mkdir(parents=True, exist_ok=True)

    try:
        from src.rust_core import run_rust_zip_pack

        rust_res = run_rust_zip_pack(
            input_dir=bundle_root,
            output_zip=out_zip,
            restore_framework_symlinks=restore_framework_symlinks,
            deterministic=deterministic,
            level=compression_level,
        )
        if isinstance(rust_res, dict) and rust_res.get("ok") is True and out_zip.is_file():
            return rust_res
    except Exception:
        pass

    virtual_map: dict[str, str] = {}
    suppressed_set: set[str] = set()
    if restore_framework_symlinks:
        planned_links, suppressed_set = plan_versioned_framework_virtual_symlinks(bundle_root)
        for v in planned_links:
            virtual_map[v.rel_path] = v.target

    top_name = bundle_root.name
    zip_dt = (2026, 1, 1, 0, 0, 0) if deterministic else None
    entry_count = 0
    symlink_count = 0
    suppressed_count = 0
    written_arcs: set[str] = set()

    def _make_info(arcname: str, *, mode: int, compress_type: int) -> zipfile.ZipInfo:
        zi = zipfile.ZipInfo(arcname)
        if zip_dt is not None:
            zi.date_time = zip_dt
        zi.create_system = 3  # Unix POSIX attributes
        zi.compress_type = compress_type
        zi.external_attr = mode << 16
        return zi

    with zipfile.ZipFile(
        out_zip,
        mode="w",
        compression=zipfile.ZIP_DEFLATED,
        compresslevel=max(1, min(9, int(compression_level))),
    ) as zf:
        root_arc = f"{top_name}/"
        zf.writestr(_make_info(root_arc, mode=stat.S_IFDIR | 0o755, compress_type=zipfile.ZIP_STORED), b"")
        written_arcs.add(root_arc)
        entry_count += 1

        for dirpath, dirnames, filenames in os.walk(bundle_root, followlinks=False):
            cur = Path(dirpath)
            dirnames.sort()
            filenames.sort()

            kept_dirs: list[str] = []
            for dname in dirnames:
                child = cur / dname
                rel = child.relative_to(bundle_root).as_posix()
                if _is_rel_suppressed(rel, suppressed_set):
                    suppressed_count += 1
                    continue
                if rel in virtual_map:
                    if not child.is_symlink():
                        suppressed_count += 1
                    continue
                if child.is_symlink():
                    target = os.readlink(child)
                    arc = f"{top_name}/{rel}"
                    zf.writestr(
                        _make_info(arc, mode=0o120777, compress_type=zipfile.ZIP_STORED),
                        target.encode("utf-8"),
                    )
                    written_arcs.add(arc)
                    entry_count += 1
                    symlink_count += 1
                else:
                    arc = f"{top_name}/{rel}/"
                    zf.writestr(_make_info(arc, mode=stat.S_IFDIR | 0o755, compress_type=zipfile.ZIP_STORED), b"")
                    written_arcs.add(arc)
                    entry_count += 1
                    kept_dirs.append(dname)
            dirnames[:] = kept_dirs

            for fname in filenames:
                child = cur / fname
                rel = child.relative_to(bundle_root).as_posix()
                if _is_rel_suppressed(rel, suppressed_set):
                    suppressed_count += 1
                    continue
                if rel in virtual_map:
                    if not child.is_symlink():
                        suppressed_count += 1
                    continue
                arc = f"{top_name}/{rel}"
                if child.is_symlink():
                    target = os.readlink(child)
                    zf.writestr(
                        _make_info(arc, mode=0o120777, compress_type=zipfile.ZIP_STORED),
                        target.encode("utf-8"),
                    )
                    written_arcs.add(arc)
                    entry_count += 1
                    symlink_count += 1
                else:
                    perm = 0o755 if is_executable_payload(child) else 0o644
                    zf.writestr(
                        _make_info(arc, mode=stat.S_IFREG | perm, compress_type=zipfile.ZIP_DEFLATED),
                        child.read_bytes(),
                    )
                    written_arcs.add(arc)
                    entry_count += 1

        for rel_path, target in sorted(virtual_map.items()):
            arc = f"{top_name}/{rel_path}"
            if arc in written_arcs:
                continue
            zf.writestr(
                _make_info(arc, mode=0o120777, compress_type=zipfile.ZIP_STORED),
                target.encode("utf-8"),
            )
            written_arcs.add(arc)
            entry_count += 1
            symlink_count += 1

    return {
        "ok": True,
        "output": str(out_zip),
        "entries": entry_count,
        "symlinks": symlink_count,
        "suppressed": suppressed_count,
        "bytes": out_zip.stat().st_size,
    }


def main(argv: Sequence[str] | None = None) -> int:
    """CLI entrypoint supporting `dmg <in.iso|App.app> <out.dmg>`, `create`, and `verify`."""
    import sys

    args = list(sys.argv[1:] if argv is None else argv)
    if not args or args[0] in ("-h", "--help"):
        print(
            "Usage:\n"
            "  dmg <input.iso|App.app> <output.dmg>\n"
            "  python3 -m src.udif_dmg_writer create <App.app> <output.dmg> [--volume-name NAME]\n"
            "  python3 -m src.udif_dmg_writer verify <output.dmg>",
            file=sys.stderr,
        )
        return 0 if args else 2

    if args[0] == "verify":
        if len(args) != 2:
            print("Usage: python3 -m src.udif_dmg_writer verify <output.dmg>", file=sys.stderr)
            return 2
        rep = verify_udzo_payload(args[1])
        print(
            f"Verified UDZO DMG: {rep.path} ({rep.file_size} B -> {rep.uncompressed_bytes} B, "
            f"zlib={rep.zlib_chunks}, sparse={rep.zero_chunks}, entries={len(rep.entries)})"
        )
        return 0

    vol_name = ""
    filtered: list[str] = []
    idx = 0
    while idx < len(args):
        tok = args[idx]
        if tok == "--volume-name" and idx + 1 < len(args):
            vol_name = args[idx + 1]
            idx += 2
            continue
        if tok.startswith("--volume-name="):
            vol_name = tok.split("=", 1)[1]
            idx += 1
            continue
        filtered.append(tok)
        idx += 1

    if filtered and filtered[0] in ("dmg", "build", "create"):
        filtered = filtered[1:]

    if len(filtered) != 2:
        print("Expected `<input.iso|App.app> <output.dmg>` arguments.", file=sys.stderr)
        return 2

    src_p = Path(filtered[0])
    dst_p = Path(filtered[1])
    if src_p.is_dir():
        create_udzo_dmg(src_p, dst_p, volume_name=vol_name, deterministic=False)
    else:
        compress_raw_image_to_udzo(src_p, dst_p, volume_name=vol_name, deterministic=False)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
