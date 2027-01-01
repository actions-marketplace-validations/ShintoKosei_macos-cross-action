// SPDX-License-Identifier: Apache-2.0
//! Hot Path 4: `apple-cross-core udzo-compress` & shared `IsoSectorSource` SIMD UDZO engine.
//!
//! `rayon` all-core parallel UDIF v4 `UDZO` `.dmg` compressor using pure-Rust
//! SIMD `flate2` (`zlib-rs`), `crc32fast::Hasher::combine`, and `memmap2`.
//! Partitions raw ISO9660+RockRidge or virtual `BundleVfs` images into 1 MiB zlib runs
//! (`0x80000005`) while preserving `>= 32 KiB` contiguous sparse zero runs
//! (`0x00000000`), and emits exact `mish` chunk tables + XML `<plist>` + 512-byte
//! `koly` v4 trailer verified by `src/udif_dmg_writer.py::verify_udzo_payload`.

#[cfg(not(target_arch = "wasm32"))]
use core_macho::constants::build_rayon_pool;
use core_macho::constants::safe_process_id;
use crc32fast::Hasher as Crc32Hasher;
use flate2::write::ZlibEncoder;
use flate2::Compression;
#[cfg(not(target_arch = "wasm32"))]
use memmap2::Mmap;
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const ISO_SECTOR_SIZE: usize = 2048;
#[cfg(test)]
const UDIF_SECTOR_SIZE: u64 = 512;
const ISO_TO_UDIF_SECTORS: u64 = 4;
const DEFAULT_CHUNK_ISO_SECTORS: usize = 512; // 512 * 2048 B = 1 MiB = 2048 UDIF sectors
const DEFAULT_CHUNK_UDIF_SECTORS: u32 = 2048;
const MIN_SPARSE_ZERO_ISO_SECTORS: usize = 16; // 16 * 2048 B = 32 KiB

const KOLY_MAGIC: &[u8; 4] = b"koly";
const KOLY_VERSION: u32 = 4;
const KOLY_SIZE: u32 = 512;
const UDIF_FLAGS_FLATTENED: u32 = 0x0000_0001;
const UDIF_IMAGE_TYPE_DEVICE: u32 = 1;
const UDIF_CHECKSUM_TYPE_CRC32: u32 = 2;
const UDIF_CHECKSUM_BIT_SIZE: u32 = 32;

const MISH_MAGIC: &[u8; 4] = b"mish";
const MISH_VERSION: u32 = 1;

const BLKX_ZERO_FILL: u32 = 0x0000_0000;
const BLKX_ZLIB: u32 = 0x8000_0005;
const BLKX_TERMINATOR: u32 = 0xFFFF_FFFF;

const DETERMINISTIC_SEGMENT_UUID: [u8; 16] = [
    0x85, 0x26, 0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x14, 0x00,
];

/// Random-access virtual or memory-mapped 2048-byte logical block provider.
/// Allows `dmg_pack` to stream directly from `.app` files into `rayon` SIMD `UDZO`
/// workers without writing a temporary `.raw.iso` file to disk.
pub trait IsoSectorSource: Sync {
    fn total_iso_sectors(&self) -> usize;
    fn is_sector_zero(&self, iso_lba: usize) -> Result<bool, String>;
    fn read_iso_range(&self, start_iso: usize, count_iso: usize, dst: &mut [u8])
        -> Result<(), String>;
}

struct SliceSectorSource<'a> {
    raw: &'a [u8],
    total_iso_sectors: usize,
}

impl IsoSectorSource for SliceSectorSource<'_> {
    fn total_iso_sectors(&self) -> usize {
        self.total_iso_sectors
    }

    fn is_sector_zero(&self, iso_lba: usize) -> Result<bool, String> {
        let start = iso_lba * ISO_SECTOR_SIZE;
        if start >= self.raw.len() {
            return Ok(true);
        }
        let end = (start + ISO_SECTOR_SIZE).min(self.raw.len());
        Ok(is_all_zero(&self.raw[start..end]))
    }

    fn read_iso_range(
        &self,
        start_iso: usize,
        count_iso: usize,
        dst: &mut [u8],
    ) -> Result<(), String> {
        let byte_start = start_iso * ISO_SECTOR_SIZE;
        let byte_len = count_iso * ISO_SECTOR_SIZE;
        debug_assert_eq!(dst.len(), byte_len);
        let avail_start = byte_start.min(self.raw.len());
        let avail_end = (byte_start + byte_len).min(self.raw.len());
        let real_part = &self.raw[avail_start..avail_end];
        dst[..real_part.len()].copy_from_slice(real_part);
        if real_part.len() < byte_len {
            dst[real_part.len()..].fill(0);
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct UdzoCompressConfig {
    pub input: PathBuf,
    pub output: PathBuf,
    pub volume_name: String,
    pub compression_level: u32,
    pub deterministic: bool,
}

#[derive(Debug, Serialize)]
pub struct UdzoCompressReport {
    pub ok: bool,
    pub input: String,
    pub output: String,
    pub input_bytes: u64,
    pub padded_bytes: u64,
    pub output_bytes: u64,
    pub total_udif_sectors: u64,
    pub zlib_chunks: u64,
    pub zero_chunks: u64,
    pub data_fork_length: u64,
    pub data_fork_crc32: u32,
    pub partition_crc32: u32,
    pub master_crc32: u32,
    pub output_sha256: String,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone, Copy)]
enum PlannedRun {
    Zlib { start_iso: usize, count_iso: usize },
    Zero { start_iso: usize, count_iso: usize },
}

pub fn is_all_zero(slice: &[u8]) -> bool {
    let (prefix, aligned, suffix) = unsafe { slice.align_to::<u64>() };
    prefix.iter().all(|&b| b == 0)
        && aligned.iter().all(|&w| w == 0)
        && suffix.iter().all(|&b| b == 0)
}

fn crc32_zeros(byte_count: usize) -> Crc32Hasher {
    static ZERO_64K: [u8; 65536] = [0u8; 65536];
    let mut hasher = Crc32Hasher::new();
    let mut rem = byte_count;
    while rem > 0 {
        let step = rem.min(ZERO_64K.len());
        hasher.update(&ZERO_64K[..step]);
        rem -= step;
    }
    hasher
}

fn pack_udif_checksum(crc32_u32: u32) -> [u8; 136] {
    let mut buf = [0u8; 136];
    buf[0..4].copy_from_slice(&UDIF_CHECKSUM_TYPE_CRC32.to_be_bytes());
    buf[4..8].copy_from_slice(&UDIF_CHECKSUM_BIT_SIZE.to_be_bytes());
    buf[8..12].copy_from_slice(&crc32_u32.to_be_bytes());
    buf
}

fn pack_mish_table(
    total_udif_sectors: u64,
    uncompressed_crc32: u32,
    runs: &[(u32, u32, u64, u64, u64, u64)],
) -> Vec<u8> {
    let num_runs = runs.len() as u32;
    let mut out = Vec::with_capacity(204 + runs.len() * 40);
    out.extend_from_slice(MISH_MAGIC);
    out.extend_from_slice(&MISH_VERSION.to_be_bytes());
    out.extend_from_slice(&0u64.to_be_bytes());
    out.extend_from_slice(&total_udif_sectors.to_be_bytes());
    out.extend_from_slice(&0u64.to_be_bytes());
    out.extend_from_slice(&(DEFAULT_CHUNK_UDIF_SECTORS + 8).to_be_bytes());
    out.extend_from_slice(&num_runs.to_be_bytes());
    for _ in 0..6 {
        out.extend_from_slice(&0u32.to_be_bytes());
    }
    out.extend_from_slice(&pack_udif_checksum(uncompressed_crc32));
    out.extend_from_slice(&num_runs.to_be_bytes());
    debug_assert_eq!(out.len(), 204);

    for &(entry_type, comment, start_sec, sec_count, comp_off, comp_len) in runs {
        out.extend_from_slice(&entry_type.to_be_bytes());
        out.extend_from_slice(&comment.to_be_bytes());
        out.extend_from_slice(&start_sec.to_be_bytes());
        out.extend_from_slice(&sec_count.to_be_bytes());
        out.extend_from_slice(&comp_off.to_be_bytes());
        out.extend_from_slice(&comp_len.to_be_bytes());
    }
    out
}

fn pack_koly_trailer(
    data_fork_length: u64,
    data_fork_crc32: u32,
    xml_offset: u64,
    xml_length: u64,
    master_crc32: u32,
    total_udif_sectors: u64,
    segment_uuid: [u8; 16],
) -> [u8; 512] {
    let mut out = [0u8; 512];
    out[0..4].copy_from_slice(KOLY_MAGIC);
    out[4..8].copy_from_slice(&KOLY_VERSION.to_be_bytes());
    out[8..12].copy_from_slice(&KOLY_SIZE.to_be_bytes());
    out[12..16].copy_from_slice(&UDIF_FLAGS_FLATTENED.to_be_bytes());
    out[32..40].copy_from_slice(&data_fork_length.to_be_bytes());
    out[56..60].copy_from_slice(&1u32.to_be_bytes());
    out[60..64].copy_from_slice(&1u32.to_be_bytes());
    out[64..80].copy_from_slice(&segment_uuid);
    out[80..216].copy_from_slice(&pack_udif_checksum(data_fork_crc32));
    out[216..224].copy_from_slice(&xml_offset.to_be_bytes());
    out[224..232].copy_from_slice(&xml_length.to_be_bytes());
    out[352..488].copy_from_slice(&pack_udif_checksum(master_crc32));
    out[488..492].copy_from_slice(&UDIF_IMAGE_TYPE_DEVICE.to_be_bytes());
    out[492..500].copy_from_slice(&total_udif_sectors.to_be_bytes());
    out
}

fn base64_encode_wrapped(data: &[u8], indent: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        b64.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        b64.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        b64.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        b64.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    let mut out = String::with_capacity(b64.len() + (b64.len() / 68 + 2) * (indent.len() + 1));
    for line in b64.as_bytes().chunks(68) {
        out.push_str(indent);
        out.push_str(std::str::from_utf8(line).unwrap());
        out.push('\n');
    }
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn render_udif_xml_plist(vol_title: &str, mish_blob: &[u8]) -> Vec<u8> {
    let title_esc = xml_escape(&format!("{vol_title} (ISO9660 : 0)"));
    let mish_b64 = base64_encode_wrapped(mish_blob, "\t\t\t\t");
    let plst_b64 = base64_encode_wrapped(&[0u8; 512], "\t\t\t\t");
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>resource-fork</key>\n\
         \t<dict>\n\
         \t\t<key>blkx</key>\n\
         \t\t<array>\n\
         \t\t\t<dict>\n\
         \t\t\t\t<key>Attributes</key>\n\
         \t\t\t\t<string>0x0050</string>\n\
         \t\t\t\t<key>CFName</key>\n\
         \t\t\t\t<string>{title_esc}</string>\n\
         \t\t\t\t<key>Data</key>\n\
         \t\t\t\t<data>\n\
         {mish_b64}\
         \t\t\t\t</data>\n\
         \t\t\t\t<key>ID</key>\n\
         \t\t\t\t<string>-1</string>\n\
         \t\t\t\t<key>Name</key>\n\
         \t\t\t\t<string>{title_esc}</string>\n\
         \t\t\t</dict>\n\
         \t\t</array>\n\
         \t\t<key>plst</key>\n\
         \t\t<array>\n\
         \t\t\t<dict>\n\
         \t\t\t\t<key>Attributes</key>\n\
         \t\t\t\t<string>0x0050</string>\n\
         \t\t\t\t<key>Data</key>\n\
         \t\t\t\t<data>\n\
         {plst_b64}\
         \t\t\t\t</data>\n\
         \t\t\t\t<key>ID</key>\n\
         \t\t\t\t<string>0</string>\n\
         \t\t\t\t<key>Name</key>\n\
         \t\t\t\t<string></string>\n\
         \t\t\t</dict>\n\
         \t\t</array>\n\
         \t</dict>\n\
         </dict>\n\
         </plist>\n"
    );
    xml.into_bytes()
}

fn deterministic_or_time_uuid(deterministic: bool) -> [u8; 16] {
    if deterministic {
        return DETERMINISTIC_SEGMENT_UUID;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut b = nanos.to_be_bytes();
    let pid = safe_process_id().to_be_bytes();
    b[0] ^= pid[0];
    b[1] ^= pid[1];
    b[2] ^= pid[2];
    b[3] ^= pid[3];
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    b
}

#[allow(clippy::too_many_arguments)]
pub fn compress_sector_source_to_udzo<S: IsoSectorSource>(
    source: &S,
    input_label: &str,
    input_bytes: u64,
    output: &Path,
    volume_name: &str,
    compression_level: u32,
    deterministic: bool,
    t0: Instant,
) -> Result<UdzoCompressReport, String> {
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating output dir {}: {e}", parent.display()))?;
        }
    }

    let vol_title: String = volume_name.trim().chars().take(27).collect();
    let vol_title = if vol_title.is_empty() {
        "disk".to_string()
    } else {
        vol_title
    };

    let total_iso_sectors = source.total_iso_sectors().max(1);
    let padded_size = (total_iso_sectors as u64) * (ISO_SECTOR_SIZE as u64);
    let total_udif_sectors = (total_iso_sectors as u64) * ISO_TO_UDIF_SECTORS;

    #[cfg(not(target_arch = "wasm32"))]
    let local_pool = build_rayon_pool(None).ok();

    let detect_zeros = || -> Result<Vec<bool>, String> {
        #[cfg(not(target_arch = "wasm32"))]
        let sec_iter = (0..total_iso_sectors).into_par_iter();
        #[cfg(target_arch = "wasm32")]
        let sec_iter = 0..total_iso_sectors;
        sec_iter.map(|sec_idx| source.is_sector_zero(sec_idx)).collect()
    };
    #[cfg(not(target_arch = "wasm32"))]
    let zero_flags: Vec<bool> = match local_pool {
        Some(ref pool) => pool.install(detect_zeros)?,
        None => detect_zeros()?,
    };
    #[cfg(target_arch = "wasm32")]
    let zero_flags: Vec<bool> = detect_zeros()?;

    let mut planned: Vec<PlannedRun> = Vec::with_capacity(total_iso_sectors / 256 + 16);
    let mut buf_start_iso: Option<usize> = None;
    let mut buf_count_iso: usize = 0;
    let mut pending_zero_start: usize = 0;
    let mut pending_zero_count: usize = 0;

    let flush_buf = |planned: &mut Vec<PlannedRun>,
                     b_start: &mut Option<usize>,
                     b_cnt: &mut usize| {
        if let Some(st) = *b_start {
            if *b_cnt > 0 {
                planned.push(PlannedRun::Zlib {
                    start_iso: st,
                    count_iso: *b_cnt,
                });
            }
        }
        *b_start = None;
        *b_cnt = 0;
    };

    let push_data_sectors = |planned: &mut Vec<PlannedRun>,
                             b_start: &mut Option<usize>,
                             b_cnt: &mut usize,
                             mut st: usize,
                             mut cnt: usize| {
        while cnt > 0 {
            if b_start.is_none() {
                *b_start = Some(st);
                *b_cnt = 0;
            }
            let room = DEFAULT_CHUNK_ISO_SECTORS - *b_cnt;
            let take = cnt.min(room);
            *b_cnt += take;
            st += take;
            cnt -= take;
            if *b_cnt >= DEFAULT_CHUNK_ISO_SECTORS {
                flush_buf(planned, b_start, b_cnt);
            }
        }
    };

    for (sec_idx, &is_zero) in zero_flags.iter().enumerate() {
        if is_zero {
            if pending_zero_count == 0 {
                pending_zero_start = sec_idx;
            }
            pending_zero_count += 1;
        } else {
            if pending_zero_count > 0 {
                let zs = pending_zero_start;
                let zc = pending_zero_count;
                pending_zero_count = 0;
                if zc >= MIN_SPARSE_ZERO_ISO_SECTORS {
                    flush_buf(&mut planned, &mut buf_start_iso, &mut buf_count_iso);
                    planned.push(PlannedRun::Zero {
                        start_iso: zs,
                        count_iso: zc,
                    });
                } else {
                    push_data_sectors(&mut planned, &mut buf_start_iso, &mut buf_count_iso, zs, zc);
                }
            }
            push_data_sectors(
                &mut planned,
                &mut buf_start_iso,
                &mut buf_count_iso,
                sec_idx,
                1,
            );
        }
    }

    if pending_zero_count > 0 {
        let zs = pending_zero_start;
        let zc = pending_zero_count;
        if zc >= MIN_SPARSE_ZERO_ISO_SECTORS {
            flush_buf(&mut planned, &mut buf_start_iso, &mut buf_count_iso);
            planned.push(PlannedRun::Zero {
                start_iso: zs,
                count_iso: zc,
            });
        } else {
            push_data_sectors(&mut planned, &mut buf_start_iso, &mut buf_count_iso, zs, zc);
        }
    }
    flush_buf(&mut planned, &mut buf_start_iso, &mut buf_count_iso);

    let has_any_zlib = planned
        .iter()
        .any(|r| matches!(r, PlannedRun::Zlib { .. }));
    if !has_any_zlib && !planned.is_empty() {
        if let PlannedRun::Zero {
            start_iso,
            count_iso,
        } = planned[0]
        {
            let first_zlib = count_iso.min(DEFAULT_CHUNK_ISO_SECTORS);
            planned[0] = PlannedRun::Zlib {
                start_iso,
                count_iso: first_zlib,
            };
            if count_iso > first_zlib {
                planned.insert(
                    1,
                    PlannedRun::Zero {
                        start_iso: start_iso + first_zlib,
                        count_iso: count_iso - first_zlib,
                    },
                );
            }
        }
    }

    let level = Compression::new(compression_level.clamp(1, 9));

    struct EncodedRun {
        is_zero: bool,
        udif_start: u64,
        udif_count: u64,
        raw_crc: Crc32Hasher,
        compressed: Option<(Vec<u8>, Crc32Hasher)>,
    }

    let encode_runs = || -> Result<Vec<EncodedRun>, String> {
        #[cfg(not(target_arch = "wasm32"))]
        let plan_iter = planned.into_par_iter();
        #[cfg(target_arch = "wasm32")]
        let plan_iter = planned.into_iter();
        plan_iter
            .map(|run| match run {
                PlannedRun::Zero {
                    start_iso,
                    count_iso,
                } => {
                    let raw_crc = crc32_zeros(count_iso * ISO_SECTOR_SIZE);
                    Ok(EncodedRun {
                        is_zero: true,
                        udif_start: (start_iso as u64) * ISO_TO_UDIF_SECTORS,
                        udif_count: (count_iso as u64) * ISO_TO_UDIF_SECTORS,
                        raw_crc,
                        compressed: None,
                    })
                }
                PlannedRun::Zlib {
                    start_iso,
                    count_iso,
                } => {
                    let byte_len = count_iso * ISO_SECTOR_SIZE;
                    let mut raw_buf = vec![0u8; byte_len];
                    source.read_iso_range(start_iso, count_iso, &mut raw_buf)?;

                    let mut raw_crc = Crc32Hasher::new();
                    raw_crc.update(&raw_buf);

                    let mut encoder =
                        ZlibEncoder::new(Vec::with_capacity(byte_len / 2 + 64), level);
                    encoder
                        .write_all(&raw_buf)
                        .map_err(|e| format!("zlib write error: {e}"))?;
                    let compressed = encoder
                        .finish()
                        .map_err(|e| format!("zlib finish error: {e}"))?;
                    let mut comp_crc = Crc32Hasher::new();
                    comp_crc.update(&compressed);

                    Ok(EncodedRun {
                        is_zero: false,
                        udif_start: (start_iso as u64) * ISO_TO_UDIF_SECTORS,
                        udif_count: (count_iso as u64) * ISO_TO_UDIF_SECTORS,
                        raw_crc,
                        compressed: Some((compressed, comp_crc)),
                    })
                }
            })
            .collect()
    };
    #[cfg(not(target_arch = "wasm32"))]
    let encoded: Vec<EncodedRun> = match local_pool {
        Some(ref pool) => pool.install(encode_runs)?,
        None => encode_runs()?,
    };
    #[cfg(target_arch = "wasm32")]
    let encoded: Vec<EncodedRun> = encode_runs()?;

    let out_file =
        File::create(output).map_err(|e| format!("Failed creating {}: {e}", output.display()))?;
    let mut writer = BufWriter::with_capacity(1024 * 1024, out_file);

    let mut total_uncomp_crc = Crc32Hasher::new();
    let mut total_data_fork_crc = Crc32Hasher::new();
    let mut sha256 = Sha256::new();
    let mut data_fork_offset = 0u64;
    let mut zlib_chunks = 0u64;
    let mut zero_chunks = 0u64;
    let mut mish_runs: Vec<(u32, u32, u64, u64, u64, u64)> = Vec::with_capacity(encoded.len() + 1);

    for er in encoded {
        total_uncomp_crc.combine(&er.raw_crc);
        if er.is_zero {
            zero_chunks += 1;
            mish_runs.push((
                BLKX_ZERO_FILL,
                0,
                er.udif_start,
                er.udif_count,
                data_fork_offset,
                0,
            ));
        } else if let Some((comp_bytes, comp_crc)) = er.compressed {
            zlib_chunks += 1;
            total_data_fork_crc.combine(&comp_crc);
            sha256.update(&comp_bytes);
            writer
                .write_all(&comp_bytes)
                .map_err(|e| format!("Write error on {}: {e}", output.display()))?;
            let clen = comp_bytes.len() as u64;
            mish_runs.push((
                BLKX_ZLIB,
                0,
                er.udif_start,
                er.udif_count,
                data_fork_offset,
                clen,
            ));
            data_fork_offset += clen;
        }
    }

    mish_runs.push((
        BLKX_TERMINATOR,
        0,
        total_udif_sectors,
        0,
        data_fork_offset,
        0,
    ));

    let partition_crc32 = total_uncomp_crc.finalize();
    let data_fork_crc32 = total_data_fork_crc.finalize();
    let master_crc32 = crc32fast::hash(&partition_crc32.to_be_bytes());

    let mish_blob = pack_mish_table(total_udif_sectors, partition_crc32, &mish_runs);
    let xml_bytes = render_udif_xml_plist(&vol_title, &mish_blob);
    let xml_offset = data_fork_offset;
    let xml_length = xml_bytes.len() as u64;

    sha256.update(&xml_bytes);
    writer
        .write_all(&xml_bytes)
        .map_err(|e| format!("Failed writing UDIF XML plist: {e}"))?;

    let koly = pack_koly_trailer(
        data_fork_offset,
        data_fork_crc32,
        xml_offset,
        xml_length,
        master_crc32,
        total_udif_sectors,
        deterministic_or_time_uuid(deterministic),
    );
    sha256.update(koly);
    writer
        .write_all(&koly)
        .map_err(|e| format!("Failed writing koly trailer: {e}"))?;
    writer
        .flush()
        .map_err(|e| format!("Failed flushing {}: {e}", output.display()))?;

    let output_bytes = data_fork_offset + xml_length + KOLY_SIZE as u64;
    let digest = sha256.finalize();
    let mut output_sha256 = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut output_sha256, "{b:02x}");
    }

    Ok(UdzoCompressReport {
        ok: true,
        input: input_label.to_string(),
        output: output.to_string_lossy().into_owned(),
        input_bytes,
        padded_bytes: padded_size,
        output_bytes,
        total_udif_sectors,
        zlib_chunks,
        zero_chunks,
        data_fork_length: data_fork_offset,
        data_fork_crc32,
        partition_crc32,
        master_crc32,
        output_sha256,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

pub fn run_udzo_compress(cfg: &UdzoCompressConfig) -> Result<UdzoCompressReport, String> {
    let t0 = Instant::now();
    if !cfg.input.is_file() {
        return Err(format!(
            "Input raw disk image does not exist: {}",
            cfg.input.display()
        ));
    }

    let raw_title = if cfg.volume_name.trim().is_empty() {
        cfg.input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("disk")
            .to_string()
    } else {
        cfg.volume_name.trim().to_string()
    };

    let in_file = File::open(&cfg.input)
        .map_err(|e| format!("Failed opening {}: {e}", cfg.input.display()))?;
    let raw_size = in_file
        .metadata()
        .map_err(|e| format!("Failed stat {}: {e}", cfg.input.display()))?
        .len();

    let padded_size = if raw_size == 0 {
        ISO_SECTOR_SIZE as u64
    } else {
        raw_size.div_ceil(ISO_SECTOR_SIZE as u64) * ISO_SECTOR_SIZE as u64
    };
    let total_iso_sectors = (padded_size / ISO_SECTOR_SIZE as u64) as usize;

    #[cfg(not(target_arch = "wasm32"))]
    let mmap_opt = if raw_size > 0 {
        Some(
            unsafe { Mmap::map(&in_file) }
                .map_err(|e| format!("Failed mmap {}: {e}", cfg.input.display()))?,
        )
    } else {
        None
    };
    #[cfg(not(target_arch = "wasm32"))]
    let raw_slice: &[u8] = mmap_opt.as_deref().unwrap_or(&[]);

    #[cfg(target_arch = "wasm32")]
    let raw_vec: Vec<u8> = if raw_size > 0 {
        drop(in_file);
        fs::read(&cfg.input)
            .map_err(|e| format!("Failed reading {}: {e}", cfg.input.display()))?
    } else {
        Vec::new()
    };
    #[cfg(target_arch = "wasm32")]
    let raw_slice: &[u8] = &raw_vec;

    let src = SliceSectorSource {
        raw: raw_slice,
        total_iso_sectors,
    };
    compress_sector_source_to_udzo(
        &src,
        &cfg.input.to_string_lossy(),
        raw_size,
        &cfg.output,
        &raw_title,
        cfg.compression_level,
        cfg.deterministic,
        t0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::ZlibDecoder;
    use std::io::Read;

    #[test]
    fn compresses_sparse_and_multi_megabyte_image_with_exact_mish_and_koly_v4() {
        let tmp = std::env::temp_dir().join(format!("apple-cross-udzo-test-{}", safe_process_id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mut raw = vec![0; 16 * ISO_SECTOR_SIZE];
        for i in 0..(768 * ISO_SECTOR_SIZE) {
            raw.push(((i * 31 + 17) & 0xFF) as u8);
        }
        raw.resize(raw.len() + 32 * ISO_SECTOR_SIZE, 0u8);

        let expected_part_crc = crc32fast::hash(&raw);
        let in_p = tmp.join("sample.iso");
        let out_p = tmp.join("sample.dmg");
        fs::write(&in_p, &raw).unwrap();

        let rep = run_udzo_compress(&UdzoCompressConfig {
            input: in_p,
            output: out_p.clone(),
            volume_name: "DemoApp".to_string(),
            compression_level: 6,
            deterministic: true,
        })
        .unwrap();

        assert!(rep.ok);
        assert_eq!(rep.partition_crc32, expected_part_crc);
        assert_eq!(rep.zero_chunks, 2);
        assert_eq!(rep.zlib_chunks, 2);
        assert_eq!(
            rep.master_crc32,
            crc32fast::hash(&expected_part_crc.to_be_bytes())
        );

        let dmg = fs::read(&out_p).unwrap();
        assert_eq!(dmg.len() as u64, rep.output_bytes);
        let trailer = &dmg[dmg.len() - 512..];
        assert_eq!(&trailer[0..4], b"koly");
        assert_eq!(u32::from_be_bytes(trailer[4..8].try_into().unwrap()), 4);
        assert_eq!(u32::from_be_bytes(trailer[8..12].try_into().unwrap()), 512);
        let df_len = u64::from_be_bytes(trailer[32..40].try_into().unwrap());
        let df_crc = u32::from_be_bytes(trailer[88..92].try_into().unwrap());
        let xml_off = u64::from_be_bytes(trailer[216..224].try_into().unwrap());
        let xml_len = u64::from_be_bytes(trailer[224..232].try_into().unwrap());
        let sec_cnt = u64::from_be_bytes(trailer[492..500].try_into().unwrap());

        assert_eq!(df_len, rep.data_fork_length);
        assert_eq!(df_crc, crc32fast::hash(&dmg[..df_len as usize]));
        assert_eq!(xml_off, df_len);
        assert_eq!(sec_cnt * UDIF_SECTOR_SIZE, raw.len() as u64);

        let xml_str =
            std::str::from_utf8(&dmg[xml_off as usize..(xml_off + xml_len) as usize]).unwrap();
        assert!(xml_str.contains("<plist version=\"1.0\">"));
        assert!(xml_str.contains("DemoApp (ISO9660 : 0)"));

        let mut dec = ZlibDecoder::new(&dmg[..df_len as usize]);
        let mut first_chunk = Vec::new();
        dec.read_to_end(&mut first_chunk).unwrap();
        assert_eq!(first_chunk.len(), 1024 * 1024);
        assert_eq!(
            &first_chunk[..],
            &raw[16 * ISO_SECTOR_SIZE..16 * ISO_SECTOR_SIZE + 1024 * 1024]
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn compresses_all_zero_image_with_non_empty_data_fork() {
        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-udzo-zero-test-{}",
            safe_process_id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let in_p = tmp.join("zeros.img");
        let out_p = tmp.join("zeros.dmg");
        fs::write(&in_p, vec![0u8; 32 * ISO_SECTOR_SIZE]).unwrap();
        let rep = run_udzo_compress(&UdzoCompressConfig {
            input: in_p,
            output: out_p.clone(),
            volume_name: "ZeroDisk".to_string(),
            compression_level: 6,
            deterministic: true,
        })
        .unwrap();
        assert!(rep.ok);
        assert!(rep.data_fork_length > 0);
        assert_eq!(rep.zlib_chunks, 1);
        assert_eq!(rep.zero_chunks, 0);

        let big_in = tmp.join("zeros_2_5mib.img");
        let big_out = tmp.join("zeros_2_5mib.dmg");
        fs::write(&big_in, vec![0u8; 1280 * ISO_SECTOR_SIZE]).unwrap();
        let big_rep = run_udzo_compress(&UdzoCompressConfig {
            input: big_in,
            output: big_out.clone(),
            volume_name: "BigZeroDisk".to_string(),
            compression_level: 6,
            deterministic: true,
        })
        .unwrap();
        assert!(big_rep.ok);
        assert!(big_rep.data_fork_length > 0);
        assert_eq!(big_rep.zlib_chunks, 1);
        assert_eq!(big_rep.zero_chunks, 1);
        let big_dmg = fs::read(&big_out).unwrap();
        let mut dec = ZlibDecoder::new(&big_dmg[..big_rep.data_fork_length as usize]);
        let mut decomp = Vec::new();
        dec.read_to_end(&mut decomp).unwrap();
        assert_eq!(decomp.len(), DEFAULT_CHUNK_ISO_SECTORS * ISO_SECTOR_SIZE);
        assert!(decomp.iter().all(|&b| b == 0));

        let _ = fs::remove_dir_all(&tmp);
    }
}
