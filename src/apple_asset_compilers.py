#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Pure-Python compilers & Darwin runtime bridges for proprietary Xcode asset formats.

Eliminates the remaining Xcode-only asset compilers (`ibtool`, `momc`, `metallib`, `coremlc`,
`intentbuilderc`) across Linux, WSL2, Pure Native Windows, and Android Termux:

  1. **Interactive `.xib` & `.storyboard` (`compile_ib_asset`)**:
     - Preserves `UILaunchScreen` plist dictionary synthesis for launch storyboards.
     - Compiles interactive UIKit/AppKit `.xib` files into genuine `NSKeyedArchiver` (`bplist00`)
       `.nib` archives (`UINibTopLevelObjectsKey`, `UINibObjectsKey`, `UINibConnectionsKey`,
       `UIProxyObject`, `UIRuntimeOutletConnection` `@IBOutlet`, `UIRuntimeEventConnection`
       `@IBAction`, `NSLayoutConstraint` AutoLayout, custom Swift module mangled class names).
     - Compiles multi-scene `.storyboard` files into `<Name>.storyboardc/` bundles (`Info.plist`
       + per-controller/view `.nib` archives + `UIStoryboardSegueTemplate` segues).
  2. **CoreData `.xcdatamodel` & `.xcdatamodeld` (`compile_coredata_asset`)**:
     - Compiles XML entity/attribute/relationship graphs into `NSKeyedArchiver` (`bplist00`)
       `.mom` files and versioned `.momd/` bundles (`VersionInfo.plist` with 32-byte SHA-256
       entity version hashes for lightweight migration).
     - Auto-generates `<Entity>+CoreDataClass.swift` and `<Entity>+CoreDataProperties.swift`
       (`@NSManaged` properties + typed `fetchRequest()`) when `codeGenerationType` is enabled.
  3. **Metal `.metal` Shaders (`compile_metal_shaders`)**:
     - Preprocesses local `#include "..."` C/Metal shared headers into `default.metal.src`.
     - Auto-generates a 4 KB Objective-C runtime constructor shim (`__apple_cross_metal_shim.m`)
       hooking `MTLDevice` `newDefaultLibrary` and `newDefaultLibraryWithBundle:error:` to compile
       `default.metal.src` via Apple's on-device GPU driver (`newLibraryWithSource:options:error:`)
       and cache `id<MTLLibrary>` transparently — **zero user code changes required**.
  4. **CoreML `.mlmodel` & `.mlpackage` (`compile_coreml_asset`)**:
     - Decodes CoreML Protobuf `ModelDescription` (`input`, `output`, feature types) using stdlib
       wire-format parsing, bundles the model, and generates Xcode-compatible `<ModelName>.swift`
       (`MLFeatureProvider` input/output wrappers + transparent `MLModel.compileModel(at:)` cache).
  5. **Siri / WidgetKit `.intentdefinition` (`compile_intentdefinition_asset`)**:
     - Parses `.intentdefinition` plist definitions (`INIntents`, `INEnums`) and synthesizes
       strongly-typed `INIntent`, `INIntentResponse`, and `INEnum` Swift source files.
"""

from __future__ import annotations

import hashlib
import plistlib
import re
import shutil
import xml.etree.ElementTree as ET
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Sequence


# ---------------------------------------------------------------------------
# 1. Pure-Python `NSKeyedArchiver` (`bplist00`) Graph Builder
# ---------------------------------------------------------------------------


class NSKeyedArchiverBuilder:
    """Constructs authentic Apple `NSKeyedArchiver` binary property lists (`bplist00`)."""

    def __init__(self) -> None:
        self._objects: list[Any] = ["$null"]
        self._class_uids: dict[tuple[str, ...], plistlib.UID] = {}
        self._string_uids: dict[str, plistlib.UID] = {}

    def uid_for_class(self, class_hierarchy: Sequence[str]) -> plistlib.UID:
        chain = tuple(class_hierarchy)
        cached = self._class_uids.get(chain)
        if cached is not None:
            return cached
        uid = self.add_raw_object(
            {
                "$classname": chain[0],
                "$classes": list(chain),
            }
        )
        self._class_uids[chain] = uid
        return uid

    def uid_for_string(self, value: str) -> plistlib.UID:
        cached = self._string_uids.get(value)
        if cached is not None:
            return cached
        uid = self.add_raw_object(value)
        self._string_uids[value] = uid
        return uid

    def reserve_slot(self) -> tuple[int, plistlib.UID]:
        idx = len(self._objects)
        self._objects.append({})
        return (idx, plistlib.UID(idx))

    def set_slot(self, idx: int, obj: Any) -> None:
        self._objects[idx] = obj

    def add_raw_object(self, obj: Any) -> plistlib.UID:
        idx = len(self._objects)
        self._objects.append(obj)
        return plistlib.UID(idx)

    def add_nsarray(self, item_uids: Sequence[plistlib.UID], *, mutable: bool = False) -> plistlib.UID:
        cls_chain = (
            ("NSMutableArray", "NSArray", "NSObject")
            if mutable
            else ("NSArray", "NSObject")
        )
        return self.add_raw_object(
            {
                "$class": self.uid_for_class(cls_chain),
                "NS.objects": list(item_uids),
            }
        )

    def add_nsdictionary(
        self,
        pairs: Sequence[tuple[plistlib.UID, plistlib.UID]],
        *,
        mutable: bool = False,
    ) -> plistlib.UID:
        cls_chain = (
            ("NSMutableDictionary", "NSDictionary", "NSObject")
            if mutable
            else ("NSDictionary", "NSObject")
        )
        return self.add_raw_object(
            {
                "$class": self.uid_for_class(cls_chain),
                "NS.keys": [k for k, _ in pairs],
                "NS.objects": [v for _, v in pairs],
            }
        )

    def add_nsdata(self, raw: bytes) -> plistlib.UID:
        return self.add_raw_object(
            {
                "$class": self.uid_for_class(("NSData", "NSObject")),
                "NS.bytes": bytes(raw),
            }
        )

    def finalize(self, root_uid: plistlib.UID) -> bytes:
        top_archive = {
            "$version": 100000,
            "$archiver": "NSKeyedArchiver",
            "$top": {"root": root_uid},
            "$objects": self._objects,
        }
        return plistlib.dumps(top_archive, fmt=plistlib.FMT_BINARY)

    def finalize_top(self, top_dict: dict[str, plistlib.UID]) -> bytes:
        """Finalize a multi-root `NSKeyedArchiver` archive (e.g. iOS `UINib` `keyedobjects.nib`)."""
        top_archive = {
            "$version": 100000,
            "$archiver": "NSKeyedArchiver",
            "$top": dict(top_dict),
            "$objects": self._objects,
        }
        return plistlib.dumps(top_archive, fmt=plistlib.FMT_BINARY)


# ---------------------------------------------------------------------------
# 2. Full Interactive `.xib` & `.storyboard` Compiler (Replaces `ibtool`)
# ---------------------------------------------------------------------------

_UI_CONTROL_EVENT_BITS: dict[str, int] = {
    "touchDown": 1 << 0,
    "touchDownRepeat": 1 << 1,
    "touchDragInside": 1 << 2,
    "touchDragOutside": 1 << 3,
    "touchDragEnter": 1 << 4,
    "touchDragExit": 1 << 5,
    "touchUpInside": 1 << 6,
    "touchUpOutside": 1 << 7,
    "touchCancel": 1 << 8,
    "valueChanged": 1 << 12,
    "primaryActionTriggered": 1 << 13,
    "editingDidBegin": 1 << 16,
    "editingChanged": 1 << 17,
    "editingDidEnd": 1 << 18,
    "editingDidEndOnExit": 1 << 19,
}

_LAYOUT_ATTR_CODES: dict[str, int] = {
    "notAnAttribute": 0,
    "left": 1,
    "right": 2,
    "top": 3,
    "bottom": 4,
    "leading": 5,
    "trailing": 6,
    "width": 7,
    "height": 8,
    "centerX": 9,
    "centerY": 10,
    "lastBaseline": 11,
    "baseline": 11,
    "firstBaseline": 12,
    "leftMargin": 13,
    "rightMargin": 14,
    "topMargin": 15,
    "bottomMargin": 16,
    "leadingMargin": 17,
    "trailingMargin": 18,
    "centerXWithinMargins": 19,
    "centerYWithinMargins": 20,
}

_LAYOUT_RELATION_CODES: dict[str, int] = {
    "lessThanOrEqual": -1,
    "equal": 0,
    "greaterThanOrEqual": 1,
}

_TAG_TO_CLASS_CHAIN_IOS: dict[str, tuple[str, ...]] = {
    "view": ("UIView", "UIResponder", "NSObject"),
    "label": ("UILabel", "UIView", "UIResponder", "NSObject"),
    "button": ("UIButton", "UIControl", "UIView", "UIResponder", "NSObject"),
    "imageView": ("UIImageView", "UIView", "UIResponder", "NSObject"),
    "stackView": ("UIStackView", "UIView", "UIResponder", "NSObject"),
    "scrollView": ("UIScrollView", "UIView", "UIResponder", "NSObject"),
    "tableView": ("UITableView", "UIScrollView", "UIView", "UIResponder", "NSObject"),
    "tableViewCell": ("UITableViewCell", "UIView", "UIResponder", "NSObject"),
    "tableViewCellContentView": ("UIView", "UIResponder", "NSObject"),
    "textField": ("UITextField", "UIControl", "UIView", "UIResponder", "NSObject"),
    "textView": ("UITextView", "UIScrollView", "UIView", "UIResponder", "NSObject"),
    "switch": ("UISwitch", "UIControl", "UIView", "UIResponder", "NSObject"),
    "slider": ("UISlider", "UIControl", "UIView", "UIResponder", "NSObject"),
    "activityIndicatorView": ("UIActivityIndicatorView", "UIView", "UIResponder", "NSObject"),
    "navigationBar": ("UINavigationBar", "UIView", "UIResponder", "NSObject"),
    "tabBar": ("UITabBar", "UIView", "UIResponder", "NSObject"),
    "toolbar": ("UIToolbar", "UIView", "UIResponder", "NSObject"),
    "viewController": ("UIViewController", "UIResponder", "NSObject"),
    "tableViewController": ("UITableViewController", "UIViewController", "UIResponder", "NSObject"),
    "navigationController": ("UINavigationController", "UIViewController", "UIResponder", "NSObject"),
    "tabBarController": ("UITabBarController", "UIViewController", "UIResponder", "NSObject"),
    "customObject": ("NSObject",),
}

_TAG_TO_CLASS_CHAIN_MACOS: dict[str, tuple[str, ...]] = {
    "window": ("NSWindow", "NSResponder", "NSObject"),
    "view": ("NSView", "NSResponder", "NSObject"),
    "customView": ("NSView", "NSResponder", "NSObject"),
    "textField": ("NSTextField", "NSControl", "NSView", "NSResponder", "NSObject"),
    "button": ("NSButton", "NSControl", "NSView", "NSResponder", "NSObject"),
    "imageView": ("NSImageView", "NSControl", "NSView", "NSResponder", "NSObject"),
    "stackView": ("NSStackView", "NSView", "NSResponder", "NSObject"),
    "scrollView": ("NSScrollView", "NSView", "NSResponder", "NSObject"),
    "viewController": ("NSViewController", "NSResponder", "NSObject"),
    "windowController": ("NSWindowController", "NSResponder", "NSObject"),
    "customObject": ("NSObject",),
}


def _mangle_objc_runtime_class(custom_class: str, custom_module: str, default_module: str) -> str:
    """Resolve ObjC runtime class string (`_TtC<len><Mod><len><Cls>` when Swift module applies)."""
    cls = custom_class.strip()
    if not cls:
        return ""
    mod = custom_module.strip()
    if not mod:
        return cls
    safe_mod = re.sub(r"[^A-Za-z0-9_]", "_", mod)
    return f"_TtC{len(safe_mod)}{safe_mod}{len(cls)}{cls}"


def _encode_ib_color(arch: NSKeyedArchiverBuilder, color_elem: ET.Element, *, is_macos: bool) -> plistlib.UID:
    r = float(color_elem.attrib.get("red", "0.0"))
    g = float(color_elem.attrib.get("green", "0.0"))
    b = float(color_elem.attrib.get("blue", "0.0"))
    a = float(color_elem.attrib.get("alpha", "1.0"))
    cls_chain = ("NSColor", "NSObject") if is_macos else ("UIDeviceRGBColor", "UIColor", "NSObject")
    rec: dict[str, Any] = {
        "$class": arch.uid_for_class(cls_chain),
        "UIRed": r,
        "UIGreen": g,
        "UIBlue": b,
        "UIAlpha": a,
        "UIColorComponentCount": 4,
    }
    sys_color = (color_elem.attrib.get("systemColor") or color_elem.attrib.get("name") or "").strip()
    if sys_color:
        rec["UISystemColorName"] = arch.uid_for_string(sys_color)
    return arch.add_raw_object(rec)


def _compile_objects_to_keyed_nib(
    object_elems: Sequence[ET.Element],
    *,
    platform: str,
    module_name: str,
    storyboard_vc_id: str = "",
) -> bytes:
    """Compile a slice of XIB/Storyboard `<objects>` XML nodes into a `keyedobjects.nib` `bplist00`."""
    is_macos = platform == "macos"
    tag_map = _TAG_TO_CLASS_CHAIN_MACOS if is_macos else _TAG_TO_CLASS_CHAIN_IOS
    arch = NSKeyedArchiverBuilder()

    id_to_uid: dict[str, plistlib.UID] = {}
    top_level_uids: list[plistlib.UID] = []
    all_object_uids: list[plistlib.UID] = []
    outlet_specs: list[tuple[str, str, str]] = []
    action_specs: list[tuple[str, str, str, str]] = []
    segue_uids: list[plistlib.UID] = []
    constraint_specs: list[tuple[plistlib.UID, ET.Element]] = []
    files_owner_uid: plistlib.UID | None = None

    if not is_macos and storyboard_vc_id:
        # F36: Apple UIStoryboardScene expects an IBFilesOwner UIProxyObject in the scene nib
        # wired to the scene's primary view controller via a `sceneViewController` outlet.
        files_owner_uid = arch.add_raw_object(
            {
                "$class": arch.uid_for_class(("UIProxyObject", "NSObject")),
                "UIProxiedObjectIdentifier": arch.uid_for_string("IBFilesOwner"),
            }
        )
        top_level_uids.append(files_owner_uid)
        all_object_uids.append(files_owner_uid)

    def _visit_node(elem: ET.Element, *, is_top: bool) -> plistlib.UID | None:
        tag = elem.tag
        obj_id = (elem.attrib.get("id") or "").strip()

        if tag == "placeholder":
            ident = (elem.attrib.get("placeholderIdentifier") or "IBFilesOwner").strip()
            proxy_cls = ("NSCustomObject", "NSObject") if is_macos else ("UIProxyObject", "NSObject")
            rec: dict[str, Any] = {
                "$class": arch.uid_for_class(proxy_cls),
            }
            if is_macos:
                rec["NSClassName"] = arch.uid_for_string(elem.attrib.get("customClass") or "NSObject")
            else:
                rec["UIProxiedObjectIdentifier"] = arch.uid_for_string(ident)
            p_uid = arch.add_raw_object(rec)
            if obj_id:
                id_to_uid[obj_id] = p_uid
            all_object_uids.append(p_uid)
            for conn_container in elem.findall("connections"):
                _collect_connections(obj_id, conn_container)
            return p_uid

        base_chain = tag_map.get(tag)
        if base_chain is None:
            return None

        custom_cls = (elem.attrib.get("customClass") or "").strip()
        custom_mod = (elem.attrib.get("customModule") or "").strip()
        if not custom_mod and elem.attrib.get("customModuleProvider") == "target":
            custom_mod = module_name
        if custom_cls:
            runtime_cls = _mangle_objc_runtime_class(custom_cls, custom_mod, module_name)
            cls_chain: tuple[str, ...] = (runtime_cls, *base_chain)
        else:
            cls_chain = base_chain

        slot_idx, node_uid = arch.reserve_slot()
        if obj_id:
            id_to_uid[obj_id] = node_uid
        all_object_uids.append(node_uid)
        if is_top:
            top_level_uids.append(node_uid)

        # Frame / Rect
        frame_str = "{{0, 0}, {390, 844}}"
        rect_elem = elem.find("rect[@key='frame']")
        if rect_elem is not None:
            fx = float(rect_elem.attrib.get("x", "0"))
            fy = float(rect_elem.attrib.get("y", "0"))
            fw = float(rect_elem.attrib.get("width", "320"))
            fh = float(rect_elem.attrib.get("height", "44"))
            frame_str = f"{{{{{fx:g}, {fy:g}}}, {{{fw:g}, {fh:g}}}}}"
            bounds_str = f"{{{{0, 0}}, {{{fw:g}, {fh:g}}}}}"
            center_str = f"{{{fx + fw * 0.5:g}, {fy + fh * 0.5:g}}}"
        else:
            bounds_str = "{{0, 0}, {390, 844}}"
            center_str = "{195, 422}"

        child_view_uids: list[plistlib.UID] = []
        for sub_container_tag in ("subviews",):
            for sub_container in elem.findall(sub_container_tag):
                for child in sub_container:
                    cuid = _visit_node(child, is_top=False)
                    if cuid is not None:
                        child_view_uids.append(cuid)

        # ViewController root `<view key="view" ...>` or `<tableView key="view" ...>`
        vc_view_uid: plistlib.UID | None = None
        for direct_child in elem:
            if direct_child.attrib.get("key") in ("view", "contentView") and direct_child.tag in tag_map:
                vc_view_uid = _visit_node(direct_child, is_top=False)

        for conn_container in elem.findall("connections"):
            _collect_connections(obj_id, conn_container)

        for constr_container in elem.findall("constraints"):
            for c_elem in constr_container.findall("constraint"):
                constraint_specs.append((node_uid, c_elem))

        obj_dict: dict[str, Any] = {
            "$class": arch.uid_for_class(cls_chain),
        }
        if is_macos:
            obj_dict["NSFrame"] = arch.uid_for_string(frame_str)
            if child_view_uids:
                obj_dict["NSSubviews"] = arch.add_nsarray(child_view_uids, mutable=True)
        else:
            if "UIView" in base_chain:
                obj_dict["UIBounds"] = arch.uid_for_string(bounds_str)
                obj_dict["UICenter"] = arch.uid_for_string(center_str)
                obj_dict["UIUserInteractionEnabled"] = elem.attrib.get("userInteractionEnabled", "YES") != "NO"
                obj_dict["UIHidden"] = elem.attrib.get("hidden", "NO") == "YES"
                obj_dict["UIAlpha"] = float(elem.attrib.get("alpha", "1.0"))
                if "tag" in elem.attrib:
                    try:
                        obj_dict["UITag"] = int(elem.attrib["tag"])
                    except ValueError:
                        pass
                if elem.attrib.get("translatesAutoresizingMaskIntoConstraints") == "NO":
                    obj_dict["UIViewAutoresizesSubviews"] = True
                bg = elem.find("color[@key='backgroundColor']")
                if bg is not None:
                    obj_dict["UIBackgroundColor"] = _encode_ib_color(arch, bg, is_macos=False)
                if child_view_uids:
                    obj_dict["UISubviews"] = arch.add_nsarray(child_view_uids, mutable=True)

            if tag == "label":
                txt = elem.attrib.get("text")
                if txt is None:
                    str_el = elem.find("string[@key='text']")
                    txt = str_el.text if str_el is not None and str_el.text else ""
                obj_dict["UIText"] = arch.uid_for_string(txt)
            elif tag == "button":
                st = elem.find("state[@key='normal']")
                title = (st.attrib.get("title") if st is not None else None) or elem.attrib.get("title") or ""
                if title:
                    obj_dict["UITitle"] = arch.uid_for_string(title)
            elif tag == "textField":
                if "text" in elem.attrib:
                    obj_dict["UIText"] = arch.uid_for_string(elem.attrib["text"])
                if "placeholder" in elem.attrib:
                    obj_dict["UIPlaceholder"] = arch.uid_for_string(elem.attrib["placeholder"])
            elif tag == "imageView":
                if "image" in elem.attrib:
                    obj_dict["UIImageName"] = arch.uid_for_string(elem.attrib["image"])

            if "UIViewController" in base_chain:
                if "title" in elem.attrib:
                    obj_dict["UITitle"] = arch.uid_for_string(elem.attrib["title"])
                if "storyboardIdentifier" in elem.attrib:
                    obj_dict["UIStoryboardIdentifier"] = arch.uid_for_string(elem.attrib["storyboardIdentifier"])
                # Leave FlutterViewController (and custom loadView controllers) without a pre-attached
                # plain UIView so UIKit invokes `-[FlutterViewController loadView]` to create FlutterView.
                if vc_view_uid is not None and not (storyboard_vc_id and custom_cls == "FlutterViewController"):
                    obj_dict["UIView"] = vc_view_uid

        arch.set_slot(slot_idx, obj_dict)
        return node_uid

    def _collect_connections(src_id: str, conn_elem: ET.Element) -> None:
        for ch in conn_elem:
            if ch.tag == "outlet":
                prop = (ch.attrib.get("property") or "").strip()
                dst = (ch.attrib.get("destination") or "").strip()
                if src_id and prop and dst:
                    outlet_specs.append((src_id, dst, prop))
            elif ch.tag == "action":
                sel = (ch.attrib.get("selector") or "").strip()
                dst = (ch.attrib.get("destination") or "").strip()
                ev = (ch.attrib.get("eventType") or "touchUpInside").strip()
                if src_id and sel and dst:
                    action_specs.append((src_id, dst, sel, ev))
            elif ch.tag == "segue":
                seg_id = (ch.attrib.get("identifier") or ch.attrib.get("id") or "segue").strip()
                dst = (ch.attrib.get("destination") or "").strip()
                kind = (ch.attrib.get("kind") or "show").strip()
                seg_cls = (
                    "UIStoryboardShowSegueTemplate"
                    if kind in ("show", "push")
                    else "UIStoryboardPresentSegueTemplate"
                )
                seg_uid = arch.add_raw_object(
                    {
                        "$class": arch.uid_for_class((seg_cls, "UIStoryboardSegueTemplate", "NSObject")),
                        "UIIdentifier": arch.uid_for_string(seg_id),
                        "UIDestinationViewControllerIdentifier": arch.uid_for_string(dst),
                        "UIPerformOnViewLoad": False,
                    }
                )
                segue_uids.append(seg_uid)

    for obj_el in object_elems:
        _visit_node(obj_el, is_top=True)

    # Encode connections
    conn_uids: list[plistlib.UID] = []
    if not is_macos and storyboard_vc_id and files_owner_uid is not None:
        scene_vc_uid = id_to_uid.get(storyboard_vc_id)
        if scene_vc_uid is not None:
            scene_conn_uid = arch.add_raw_object(
                {
                    "$class": arch.uid_for_class(("UIRuntimeOutletConnection", "UIRuntimeConnection", "NSObject")),
                    "UISource": files_owner_uid,
                    "UIDestination": scene_vc_uid,
                    "UILabel": arch.uid_for_string("sceneViewController"),
                }
            )
            conn_uids.append(scene_conn_uid)
            all_object_uids.append(scene_conn_uid)
    for src_id, dst_id, prop in outlet_specs:
        s_uid = id_to_uid.get(src_id)
        d_uid = id_to_uid.get(dst_id)
        if s_uid is not None and d_uid is not None:
            if is_macos:
                conn_uids.append(
                    arch.add_raw_object(
                        {
                            "$class": arch.uid_for_class(("NSNibOutletConnector", "NSNibConnector", "NSObject")),
                            "NSSource": s_uid,
                            "NSDestination": d_uid,
                            "NSLabel": arch.uid_for_string(prop),
                        }
                    )
                )
            else:
                conn_uids.append(
                    arch.add_raw_object(
                        {
                            "$class": arch.uid_for_class(("UIRuntimeOutletConnection", "UIRuntimeConnection", "NSObject")),
                            "UISource": s_uid,
                            "UIDestination": d_uid,
                            "UILabel": arch.uid_for_string(prop),
                        }
                    )
                )

    for src_id, dst_id, sel, ev_name in action_specs:
        s_uid = id_to_uid.get(src_id)
        d_uid = id_to_uid.get(dst_id)
        if s_uid is not None and d_uid is not None:
            if is_macos:
                conn_uids.append(
                    arch.add_raw_object(
                        {
                            "$class": arch.uid_for_class(("NSNibControlConnector", "NSNibConnector", "NSObject")),
                            "NSSource": d_uid,
                            "NSDestination": s_uid,
                            "NSLabel": arch.uid_for_string(sel),
                        }
                    )
                )
            else:
                mask = _UI_CONTROL_EVENT_BITS.get(ev_name, 1 << 6)
                conn_uids.append(
                    arch.add_raw_object(
                        {
                            "$class": arch.uid_for_class(("UIRuntimeEventConnection", "UIRuntimeConnection", "NSObject")),
                            "UISource": s_uid,
                            "UIDestination": d_uid,
                            "UILabel": arch.uid_for_string(sel),
                            "UIEventMask": mask,
                        }
                    )
                )

    # Encode AutoLayout constraints
    constraint_uids: list[plistlib.UID] = []
    for owner_uid, c_el in constraint_specs:
        first_id = (c_el.attrib.get("firstItem") or "").strip()
        first_uid = id_to_uid.get(first_id, owner_uid)
        first_attr = _LAYOUT_ATTR_CODES.get(c_el.attrib.get("firstAttribute", "notAnAttribute"), 0)
        rel = _LAYOUT_RELATION_CODES.get(c_el.attrib.get("relation", "equal"), 0)
        sec_id = (c_el.attrib.get("secondItem") or "").strip()
        sec_uid = id_to_uid.get(sec_id) if sec_id else None
        sec_attr = _LAYOUT_ATTR_CODES.get(c_el.attrib.get("secondAttribute", "notAnAttribute"), 0)
        mult = float(c_el.attrib.get("multiplier", "1.0"))
        const = float(c_el.attrib.get("constant", "0.0"))
        prio = float(c_el.attrib.get("priority", "1000.0"))
        crec: dict[str, Any] = {
            "$class": arch.uid_for_class(("NSLayoutConstraint", "NSObject")),
            "NSFirstItem": first_uid,
            "NSFirstAttributeV2": first_attr,
            "NSRelation": rel,
            "NSSecondAttributeV2": sec_attr,
            "NSMultiplier": mult,
            "NSConstantV2": const,
            "NSPriority": int(round(prio)),
            "NSShouldBeArchived": True,
        }
        if sec_uid is not None:
            crec["NSSecondItem"] = sec_uid
        c_uid = arch.add_raw_object(crec)
        constraint_uids.append(c_uid)
        all_object_uids.append(c_uid)

    if is_macos:
        root_uid = arch.add_raw_object(
            {
                "$class": arch.uid_for_class(("NSIBObjectData", "NSObject")),
                "NSObjectsKeys": arch.add_nsarray(all_object_uids, mutable=True),
                "NSConnections": arch.add_nsarray(conn_uids, mutable=True),
                "NSTopLevelObjects": arch.add_nsarray(top_level_uids, mutable=True),
                "NSFramework": arch.uid_for_string("AppKit"),
            }
        )
        return arch.finalize(root_uid)

    # F36: iOS UINib decodes UINibTopLevelObjectsKey / UINibConnectionsKey / UINibObjectsKey
    # directly from the NSKeyedArchiver `$top` dictionary (not nested under `"root"`).
    top_dict: dict[str, plistlib.UID] = {
        "UINibTopLevelObjectsKey": arch.add_nsarray(top_level_uids),
        "UINibObjectsKey": arch.add_nsarray(all_object_uids),
        "UINibConnectionsKey": arch.add_nsarray(conn_uids),
        "UINibVisibleWindowsKey": arch.add_nsarray([]),
        "UINibAccessibilityConfigurationsKey": arch.add_nsarray([]),
        "UINibTraitStorageListsKey": arch.add_nsarray([]),
        "UINibKeyValuePairsKey": arch.add_nsarray([]),
    }
    if segue_uids:
        top_dict["UIStoryboardSegueTemplates"] = arch.add_nsarray(segue_uids)
    return arch.finalize_top(top_dict)


def compile_ib_asset(
    ib_path: str | Path,
    resources_out: str | Path,
    *,
    platform: str = "ios",
    module_name: str = "App",
) -> dict[str, Any]:
    """Compile `.xib` -> `.nib` or `.storyboard` -> `.storyboardc` (+ `UILaunchScreen` dict when launchScreen)."""
    from src.xcassets_compiler import compile_storyboard_or_xib

    src = Path(ib_path)
    out_dir = Path(resources_out)
    out_dir.mkdir(parents=True, exist_ok=True)

    # First check launch-screen metadata via existing bridge
    launch_meta = compile_storyboard_or_xib(src, out_dir)
    root = ET.fromstring(src.read_text(encoding="utf-8"))
    ext = src.suffix.lower()

    if ext == ".xib":
        objs_container = root.find("objects")
        obj_elems = list(objs_container) if objs_container is not None else []
        nib_bytes = _compile_objects_to_keyed_nib(obj_elems, platform=platform, module_name=module_name)
        nib_out = out_dir / f"{src.stem}.nib"
        if nib_out.is_dir():
            shutil.rmtree(nib_out)
        nib_out.write_bytes(nib_bytes)
        return {
            **launch_meta,
            "compiled_path": str(nib_out),
            "format": "nib",
            "scene_count": 1,
        }

    # `.storyboard` -> `<Stem>.storyboardc/`
    sbc_dir = out_dir / f"{src.stem}.storyboardc"
    if sbc_dir.exists():
        shutil.rmtree(sbc_dir)
    sbc_dir.mkdir(parents=True, exist_ok=True)

    initial_vc_id = (root.attrib.get("initialViewController") or "").strip()
    vc_map: dict[str, str] = {}
    designated_entry = ""
    scene_count = 0

    for idx, scene in enumerate(root.findall(".//scenes/scene")):
        objs_el = scene.find("objects")
        if objs_el is None:
            continue
        obj_children = list(objs_el)
        if not obj_children:
            continue
        scene_count += 1

        # Identify primary view controller in scene
        vc_el = next((el for el in obj_children if el.tag != "placeholder"), obj_children[0])
        vc_xml_id = (vc_el.attrib.get("id") or f"Scene{idx}").strip()
        sb_ident = (vc_el.attrib.get("storyboardIdentifier") or vc_xml_id).strip()
        nib_stem = f"UIViewController-{vc_xml_id}"

        nib_bytes = _compile_objects_to_keyed_nib(
            obj_children,
            platform=platform,
            module_name=module_name,
            storyboard_vc_id=vc_xml_id,
        )
        (sbc_dir / f"{nib_stem}.nib").write_bytes(nib_bytes)
        # F34: UIStoryboard looks up UIStoryboardDesignatedEntryPointIdentifier (nib_stem)
        # directly as a key in UIViewControllerIdentifiersToNibNames, alongside raw XML id
        # and explicit storyboardIdentifier.
        vc_map[nib_stem] = nib_stem
        vc_map[sb_ident] = nib_stem
        if vc_xml_id not in vc_map:
            vc_map[vc_xml_id] = nib_stem
        if (initial_vc_id and vc_xml_id == initial_vc_id) or not designated_entry:
            designated_entry = nib_stem

    if designated_entry and designated_entry not in vc_map:
        vc_map[designated_entry] = designated_entry

    sb_plist: dict[str, Any] = {
        "UIStoryboardVersion": 1,
        "UIViewControllerIdentifiersToNibNames": vc_map,
    }
    if designated_entry:
        sb_plist["UIStoryboardDesignatedEntryPointIdentifier"] = designated_entry

    (sbc_dir / "Info.plist").write_bytes(plistlib.dumps(sb_plist, fmt=plistlib.FMT_BINARY))
    return {
        **launch_meta,
        "compiled_path": str(sbc_dir),
        "format": "storyboardc",
        "scene_count": scene_count,
        "designated_entry": designated_entry,
    }


# ---------------------------------------------------------------------------
# 3. CoreData `.xcdatamodel` & `.xcdatamodeld` Compiler (Replaces `momc`)
# ---------------------------------------------------------------------------

_COREDATA_ATTR_TYPES: dict[str, tuple[int, str, bool]] = {
    # xml_type -> (NSAttributeType, swift_type, is_scalar_non_optional_eligible)
    "Undefined": (0, "Any?", False),
    "Integer 16": (100, "Int16", True),
    "Integer 32": (200, "Int32", True),
    "Integer 64": (300, "Int64", True),
    "Decimal": (400, "NSDecimalNumber", False),
    "Double": (500, "Double", True),
    "Float": (600, "Float", True),
    "String": (700, "String", False),
    "Boolean": (800, "Bool", True),
    "Date": (900, "Date", False),
    "Binary": (1000, "Data", False),
    "URI": (1100, "URL", False),
    "UUID": (1200, "UUID", False),
    "Transformable": (1800, "NSObject", False),
}

_COREDATA_DELETE_RULES: dict[str, int] = {
    "No Action": 0,
    "Nullify": 1,
    "Cascade": 2,
    "Deny": 3,
}


@dataclass
class _CoreDataAttr:
    name: str
    attr_type_code: int
    swift_type: str
    is_scalar: bool
    optional: bool
    uses_scalar: bool
    default_val: Any = None
    transformer_name: str = ""


@dataclass
class _CoreDataRel:
    name: str
    destination_entity: str
    inverse_name: str
    inverse_entity: str
    delete_rule: int
    to_many: bool
    ordered: bool
    optional: bool
    min_count: int
    max_count: int


@dataclass
class _CoreDataEntity:
    name: str
    represented_class: str
    parent_entity: str
    is_abstract: bool
    code_gen: str  # "class" | "category" | ""
    version_hash_modifier: str
    attributes: list[_CoreDataAttr] = field(default_factory=list)
    relationships: list[_CoreDataRel] = field(default_factory=list)
    uniqueness_constraints: list[list[str]] = field(default_factory=list)


def _parse_xcdatamodel_xml(xcdatamodel_dir: Path) -> list[_CoreDataEntity]:
    contents_xml = xcdatamodel_dir / "contents"
    if not contents_xml.is_file():
        raise FileNotFoundError(f"Missing CoreData model contents XML: {contents_xml}")
    root = ET.fromstring(contents_xml.read_text(encoding="utf-8"))
    entities: list[_CoreDataEntity] = []

    for ent_el in root.findall("entity"):
        ename = (ent_el.attrib.get("name") or "").strip()
        if not ename:
            continue
        rep_cls = (ent_el.attrib.get("representedClassName") or ename).strip().lstrip(".")
        ent = _CoreDataEntity(
            name=ename,
            represented_class=rep_cls,
            parent_entity=(ent_el.attrib.get("parentEntity") or "").strip(),
            is_abstract=ent_el.attrib.get("isAbstract", "NO") == "YES",
            code_gen=(ent_el.attrib.get("codeGenerationType") or "").strip().lower(),
            version_hash_modifier=(ent_el.attrib.get("versionHashModifier") or "").strip(),
        )
        for attr_el in ent_el.findall("attribute"):
            aname = (attr_el.attrib.get("name") or "").strip()
            if not aname:
                continue
            raw_type = (attr_el.attrib.get("attributeType") or "Undefined").strip()
            t_code, sw_type, is_scalar = _COREDATA_ATTR_TYPES.get(raw_type, (0, "Any", False))
            opt = attr_el.attrib.get("optional", "YES") != "NO"
            uses_scalar = attr_el.attrib.get("usesScalarValueType", "YES") != "NO"
            raw_def = attr_el.attrib.get("defaultValueString")
            def_val: Any = None
            if raw_def is not None:
                if t_code in (100, 200, 300):
                    try:
                        def_val = int(raw_def)
                    except ValueError:
                        def_val = 0
                elif t_code in (500, 600):
                    try:
                        def_val = float(raw_def)
                    except ValueError:
                        def_val = 0.0
                elif t_code == 800:
                    def_val = raw_def.strip().upper() in ("YES", "TRUE", "1")
                elif t_code == 700:
                    def_val = raw_def
            ent.attributes.append(
                _CoreDataAttr(
                    name=aname,
                    attr_type_code=t_code,
                    swift_type=sw_type,
                    is_scalar=is_scalar,
                    optional=opt,
                    uses_scalar=uses_scalar,
                    default_val=def_val,
                    transformer_name=(attr_el.attrib.get("valueTransformerName") or "").strip(),
                )
            )
        for rel_el in ent_el.findall("relationship"):
            rname = (rel_el.attrib.get("name") or "").strip()
            if not rname:
                continue
            to_many = rel_el.attrib.get("toMany", "NO") == "YES"
            max_c = int(rel_el.attrib.get("maxCount", "0" if to_many else "1") or ("0" if to_many else "1"))
            min_c = int(rel_el.attrib.get("minCount", "0") or "0")
            ent.relationships.append(
                _CoreDataRel(
                    name=rname,
                    destination_entity=(rel_el.attrib.get("destinationEntity") or "").strip(),
                    inverse_name=(rel_el.attrib.get("inverseName") or "").strip(),
                    inverse_entity=(rel_el.attrib.get("inverseEntity") or "").strip(),
                    delete_rule=_COREDATA_DELETE_RULES.get(rel_el.attrib.get("deletionRule", "Nullify"), 1),
                    to_many=to_many,
                    ordered=rel_el.attrib.get("ordered", "NO") == "YES",
                    optional=rel_el.attrib.get("optional", "YES") != "NO",
                    min_count=min_c,
                    max_count=max_c,
                )
            )
        for uc_container in ent_el.findall("uniquenessConstraints"):
            for uc_el in uc_container.findall("uniquenessConstraint"):
                cols = [
                    (c.attrib.get("value") or "").strip()
                    for c in uc_el.findall("constraint")
                    if (c.attrib.get("value") or "").strip()
                ]
                if cols:
                    ent.uniqueness_constraints.append(cols)
        entities.append(ent)
    return entities


def _compute_entity_version_hash(ent: _CoreDataEntity) -> bytes:
    h = hashlib.sha256()
    h.update(f"entity:{ent.name}:{ent.represented_class}:{ent.parent_entity}:{ent.is_abstract}:{ent.version_hash_modifier}\n".encode("utf-8"))
    for a in sorted(ent.attributes, key=lambda x: x.name):
        h.update(f"attr:{a.name}:{a.attr_type_code}:{int(a.optional)}\n".encode("utf-8"))
    for r in sorted(ent.relationships, key=lambda x: x.name):
        h.update(f"rel:{r.name}:{r.destination_entity}:{r.inverse_name}:{r.delete_rule}:{r.min_count}:{r.max_count}:{int(r.ordered)}\n".encode("utf-8"))
    return h.digest()


def _serialize_entities_to_mom_bytes(entities: Sequence[_CoreDataEntity]) -> tuple[bytes, dict[str, bytes]]:
    arch = NSKeyedArchiverBuilder()
    entity_slots: dict[str, tuple[int, plistlib.UID]] = {}
    for ent in entities:
        entity_slots[ent.name] = arch.reserve_slot()

    rel_slots: dict[tuple[str, str], tuple[int, plistlib.UID, _CoreDataRel]] = {}
    ent_prop_pairs: dict[str, list[tuple[plistlib.UID, plistlib.UID]]] = {}
    version_hashes: dict[str, bytes] = {}

    for ent in entities:
        version_hashes[ent.name] = _compute_entity_version_hash(ent)
        _, ent_uid = entity_slots[ent.name]
        props: list[tuple[plistlib.UID, plistlib.UID]] = []

        for attr in ent.attributes:
            arec: dict[str, Any] = {
                "$class": arch.uid_for_class(("NSAttributeDescription", "NSPropertyDescription", "NSObject")),
                "NSPropertyName": arch.uid_for_string(attr.name),
                "NSEntity": ent_uid,
                "NSAttributeType": attr.attr_type_code,
                "NSIsOptional": attr.optional,
                "NSIsTransient": False,
            }
            if attr.default_val is not None:
                if isinstance(attr.default_val, str):
                    arec["NSDefaultValue"] = arch.uid_for_string(attr.default_val)
                else:
                    arec["NSDefaultValue"] = attr.default_val
            if attr.transformer_name:
                arec["NSValueTransformerName"] = arch.uid_for_string(attr.transformer_name)
            a_uid = arch.add_raw_object(arec)
            props.append((arch.uid_for_string(attr.name), a_uid))

        for rel in ent.relationships:
            r_idx, r_uid = arch.reserve_slot()
            rel_slots[(ent.name, rel.name)] = (r_idx, r_uid, rel)
            props.append((arch.uid_for_string(rel.name), r_uid))

        ent_prop_pairs[ent.name] = props

    # Populate relationship slots with bidirectional entity & inverse UIDs
    for (ename, rname), (r_idx, _r_uid, rel) in rel_slots.items():
        _, ent_uid = entity_slots[ename]
        rrec: dict[str, Any] = {
            "$class": arch.uid_for_class(("NSRelationshipDescription", "NSPropertyDescription", "NSObject")),
            "NSPropertyName": arch.uid_for_string(rname),
            "NSEntity": ent_uid,
            "NSDeleteRule": rel.delete_rule,
            "NSIsOptional": rel.optional,
            "NSIsTransient": False,
            "NSMaxCount": rel.max_count,
            "NSMinCount": rel.min_count,
            "NSIsOrdered": rel.ordered,
        }
        if rel.destination_entity and rel.destination_entity in entity_slots:
            _, dst_uid = entity_slots[rel.destination_entity]
            rrec["NSDestinationEntity"] = dst_uid
            rrec["NSDestinationEntityName"] = arch.uid_for_string(rel.destination_entity)
        if rel.inverse_name and (rel.destination_entity, rel.inverse_name) in rel_slots:
            _, inv_uid, _ = rel_slots[(rel.destination_entity, rel.inverse_name)]
            rrec["NSInverseRelationship"] = inv_uid
            rrec["NSInverseRelationshipName"] = arch.uid_for_string(rel.inverse_name)
        arch.set_slot(r_idx, rrec)

    # Populate entity slots (including parent/subentity hierarchy)
    children_map: dict[str, list[str]] = {e.name: [] for e in entities}
    for ent in entities:
        if ent.parent_entity and ent.parent_entity in children_map:
            children_map[ent.parent_entity].append(ent.name)

    top_ent_pairs: list[tuple[plistlib.UID, plistlib.UID]] = []
    for ent in entities:
        e_idx, e_uid = entity_slots[ent.name]
        erec: dict[str, Any] = {
            "$class": arch.uid_for_class(("NSEntityDescription", "NSObject")),
            "NSEntityName": arch.uid_for_string(ent.name),
            "NSClassNameForEntity": arch.uid_for_string(ent.represented_class),
            "NSIsAbstract": ent.is_abstract,
            "NSProperties": arch.add_nsdictionary(ent_prop_pairs[ent.name], mutable=True),
            "NSVersionHashModifier": arch.uid_for_string(ent.version_hash_modifier),
        }
        if ent.parent_entity and ent.parent_entity in entity_slots:
            erec["NSSuperentity"] = entity_slots[ent.parent_entity][1]
        sub_names = children_map.get(ent.name) or []
        if sub_names:
            erec["NSSubentities"] = arch.add_nsdictionary(
                [(arch.uid_for_string(sn), entity_slots[sn][1]) for sn in sub_names],
                mutable=True,
            )
        if ent.uniqueness_constraints:
            uc_arrs = [
                arch.add_nsarray([arch.uid_for_string(c) for c in cols])
                for cols in ent.uniqueness_constraints
            ]
            erec["NSUniquenessConstraints"] = arch.add_nsarray(uc_arrs)
        arch.set_slot(e_idx, erec)
        top_ent_pairs.append((arch.uid_for_string(ent.name), e_uid))

    model_uid = arch.add_raw_object(
        {
            "$class": arch.uid_for_class(("NSManagedObjectModel", "NSObject")),
            "NSEntities": arch.add_nsdictionary(top_ent_pairs, mutable=True),
            "NSFetchRequestTemplates": arch.add_nsdictionary([], mutable=True),
            "NSVersionIdentifiers": arch.add_nsarray([]),
        }
    )
    return (arch.finalize(model_uid), version_hashes)


def _generate_coredata_swift_sources(entities: Sequence[_CoreDataEntity], codegen_dir: Path) -> list[Path]:
    generated: list[Path] = []
    entity_map = {e.name: e for e in entities}

    for ent in entities:
        if ent.code_gen not in ("class", "category"):
            continue
        codegen_dir.mkdir(parents=True, exist_ok=True)
        cls_name = ent.represented_class or ent.name
        super_cls = (
            (entity_map[ent.parent_entity].represented_class or ent.parent_entity)
            if (ent.parent_entity and ent.parent_entity in entity_map)
            else "NSManagedObject"
        )

        if ent.code_gen == "class":
            class_file = codegen_dir / f"{cls_name}+CoreDataClass.swift"
            class_file.write_text(
                "import Foundation\n"
                "import CoreData\n\n"
                f"@objc({cls_name})\n"
                f"public class {cls_name}: {super_cls} {{\n"
                "}\n",
                encoding="utf-8",
            )
            generated.append(class_file)

        props_file = codegen_dir / f"{cls_name}+CoreDataProperties.swift"
        lines = [
            "import Foundation",
            "import CoreData",
            "",
            f"extension {cls_name} {{",
            f'    @nonobjc public class func fetchRequest() -> NSFetchRequest<{cls_name}> {{',
            f'        return NSFetchRequest<{cls_name}>(entityName: "{ent.name}")',
            "    }",
            "",
        ]
        for attr in ent.attributes:
            if attr.is_scalar and attr.uses_scalar:
                sw_t = attr.swift_type
            else:
                sw_t = f"{attr.swift_type}?" if attr.optional and not attr.swift_type.endswith("?") else attr.swift_type
            lines.append(f"    @NSManaged public var {attr.name}: {sw_t}")

        for rel in ent.relationships:
            if rel.to_many:
                coll = "NSOrderedSet?" if rel.ordered else "NSSet?"
                lines.append(f"    @NSManaged public var {rel.name}: {coll}")
            else:
                dst_cls = (
                    (entity_map[rel.destination_entity].represented_class or rel.destination_entity)
                    if rel.destination_entity in entity_map
                    else (rel.destination_entity or "NSManagedObject")
                )
                opt_s = "?" if rel.optional else ""
                lines.append(f"    @NSManaged public var {rel.name}: {dst_cls}{opt_s}")

        lines.append("}")
        if not ent.parent_entity:
            lines.append(f"extension {cls_name}: Identifiable {{}}")
        props_file.write_text("\n".join(lines) + "\n", encoding="utf-8")
        generated.append(props_file)

    return generated


def compile_coredata_asset(
    model_path: str | Path,
    resources_out: str | Path,
    *,
    codegen_dir: str | Path | None = None,
) -> dict[str, Any]:
    """Compile `.xcdatamodel` -> `.mom` or `.xcdatamodeld` -> `.momd` (+ optional Swift codegen)."""
    src = Path(model_path)
    out_dir = Path(resources_out)
    out_dir.mkdir(parents=True, exist_ok=True)
    cgen = Path(codegen_dir) if codegen_dir is not None else None

    if src.suffix.lower() == ".xcdatamodel":
        entities = _parse_xcdatamodel_xml(src)
        mom_bytes, hashes = _serialize_entities_to_mom_bytes(entities)
        mom_out = out_dir / f"{src.stem}.mom"
        mom_out.write_bytes(mom_bytes)
        gen_files = _generate_coredata_swift_sources(entities, cgen) if cgen is not None else []
        return {
            "compiled_path": str(mom_out),
            "format": "mom",
            "entities": [e.name for e in entities],
            "generated_swift_files": [str(p) for p in gen_files],
            "version_hashes": {k: v.hex() for k, v in hashes.items()},
        }

    # `.xcdatamodeld` bundle
    momd_dir = out_dir / f"{src.stem}.momd"
    if momd_dir.exists():
        shutil.rmtree(momd_dir)
    momd_dir.mkdir(parents=True, exist_ok=True)

    sub_models = sorted(p for p in src.glob("*.xcdatamodel") if p.is_dir())
    if not sub_models:
        raise ValueError(f"No *.xcdatamodel versions found inside {src}")

    current_ver_stem = sub_models[-1].stem
    xccur = src / ".xccurrentversion"
    if xccur.is_file():
        try:
            cur_plist = plistlib.loads(xccur.read_bytes())
            raw_cur = str(cur_plist.get("_XCCurrentVersionName") or "").strip()
            if raw_cur:
                current_ver_stem = Path(raw_cur).stem
        except Exception:
            pass

    all_hashes: dict[str, dict[str, bytes]] = {}
    active_entities: list[_CoreDataEntity] = []
    for sub in sub_models:
        ents = _parse_xcdatamodel_xml(sub)
        mom_bytes, hashes = _serialize_entities_to_mom_bytes(ents)
        (momd_dir / f"{sub.stem}.mom").write_bytes(mom_bytes)
        all_hashes[sub.stem] = hashes
        if sub.stem == current_ver_stem or not active_entities:
            active_entities = ents

    version_info = {
        "NSManagedObjectModel_CurrentVersionName": current_ver_stem,
        "NSManagedObjectModel_VersionHashes": all_hashes,
    }
    (momd_dir / "VersionInfo.plist").write_bytes(plistlib.dumps(version_info, fmt=plistlib.FMT_BINARY))
    gen_files = _generate_coredata_swift_sources(active_entities, cgen) if cgen is not None else []
    return {
        "compiled_path": str(momd_dir),
        "format": "momd",
        "current_version": current_ver_stem,
        "entities": [e.name for e in active_entities],
        "generated_swift_files": [str(p) for p in gen_files],
    }


# ---------------------------------------------------------------------------
# 4. Metal `.metal` Preprocessor & Zero-Code-Change `MTLDevice` Runtime JIT Shim
# ---------------------------------------------------------------------------

_LOCAL_INCLUDE_RE = re.compile(r'^\s*#\s*include\s+"([^"]+)"\s*$')

_METAL_OBJC_RUNTIME_SHIM = r"""/* Auto-synthesized zero-code-change Metal runtime shader bridge (Apache-2.0).
 * Transparently hooks -[MTLDevice newDefaultLibrary] and -[MTLDevice newDefaultLibraryWithBundle:error:]
 * when no offline `default.metallib` AIR bitcode exists, compiling bundled `default.metal.src`
 * via Apple's official on-device Metal compiler (`newLibraryWithSource:options:error:`) and caching it.
 */
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <objc/runtime.h>

static NSMutableDictionary<NSString *, id<MTLLibrary>> *gAppleCrossMetalCache = nil;
static IMP gOrigNewDefaultLibrary = NULL;
static IMP gOrigNewDefaultLibraryWithBundle = NULL;

static id<MTLLibrary> _appleCrossCompileBundledMetal(id<MTLDevice> device, NSBundle *bundle, NSError **errorOut) {
    if (!device) {
        return nil;
    }
    NSBundle *targetBundle = bundle ?: [NSBundle mainBundle];
    NSString *cacheKey = [NSString stringWithFormat:@"%p::%@", device, [targetBundle bundlePath] ?: @"main"];
    @synchronized ([NSBundle class]) {
        if (!gAppleCrossMetalCache) {
            gAppleCrossMetalCache = [[NSMutableDictionary alloc] init];
        }
        id<MTLLibrary> cached = gAppleCrossMetalCache[cacheKey];
        if (cached) {
            return cached;
        }
        NSURL *srcURL = [targetBundle URLForResource:@"default.metal" withExtension:@"src"];
        if (!srcURL) {
            return nil;
        }
        NSError *readErr = nil;
        NSString *mslSource = [NSString stringWithContentsOfURL:srcURL encoding:NSUTF8StringEncoding error:&readErr];
        if (!mslSource || [mslSource length] == 0) {
            if (errorOut) {
                *errorOut = readErr;
            }
            return nil;
        }
        MTLCompileOptions *opts = [[MTLCompileOptions alloc] init];
        NSError *compileErr = nil;
        id<MTLLibrary> compiled = [device newLibraryWithSource:mslSource options:opts error:&compileErr];
        if (compiled) {
            gAppleCrossMetalCache[cacheKey] = compiled;
        } else if (errorOut) {
            *errorOut = compileErr;
        }
        return compiled;
    }
}

static id<MTLLibrary> _appleCross_newDefaultLibrary(id self, SEL _cmd) {
    if (gOrigNewDefaultLibrary) {
        id<MTLLibrary> nativeLib = ((id<MTLLibrary>(*)(id, SEL))gOrigNewDefaultLibrary)(self, _cmd);
        if (nativeLib) {
            return nativeLib;
        }
    }
    return _appleCrossCompileBundledMetal((id<MTLDevice>)self, [NSBundle mainBundle], NULL);
}

static id<MTLLibrary> _appleCross_newDefaultLibraryWithBundle(id self, SEL _cmd, NSBundle *bundle, NSError **error) {
    if (gOrigNewDefaultLibraryWithBundle) {
        id<MTLLibrary> nativeLib = ((id<MTLLibrary>(*)(id, SEL, NSBundle *, NSError **))gOrigNewDefaultLibraryWithBundle)(self, _cmd, bundle, error);
        if (nativeLib) {
            return nativeLib;
        }
    }
    return _appleCrossCompileBundledMetal((id<MTLDevice>)self, bundle, error);
}

__attribute__((constructor))
static void _appleCrossInstallMetalDefaultLibraryBridge(void) {
    @autoreleasepool {
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        if (!dev) {
            return;
        }
        Class devCls = object_getClass(dev);
        if (!devCls) {
            return;
        }
        SEL selDef = @selector(newDefaultLibrary);
        Method mDef = class_getInstanceMethod(devCls, selDef);
        if (mDef) {
            gOrigNewDefaultLibrary = method_setImplementation(mDef, (IMP)_appleCross_newDefaultLibrary);
        }
        SEL selBun = @selector(newDefaultLibraryWithBundle:error:);
        Method mBun = class_getInstanceMethod(devCls, selBun);
        if (mBun) {
            gOrigNewDefaultLibraryWithBundle = method_setImplementation(mBun, (IMP)_appleCross_newDefaultLibraryWithBundle);
        }
    }
}
"""


def _expand_local_metal_includes(
    src_file: Path,
    search_dirs: Sequence[Path],
    visited: set[Path],
) -> str:
    resolved = src_file.resolve()
    if resolved in visited:
        return ""
    visited.add(resolved)
    out_lines: list[str] = []
    for line in resolved.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.strip() == "#pragma once":
            continue
        m = _LOCAL_INCLUDE_RE.match(line)
        if m:
            inc_rel = m.group(1)
            hit: Path | None = None
            for base in (resolved.parent, *search_dirs):
                cand = (base / inc_rel).resolve()
                if cand.is_file():
                    hit = cand
                    break
            if hit is not None:
                out_lines.append(f"// --- begin #include \"{inc_rel}\" ---")
                out_lines.append(_expand_local_metal_includes(hit, search_dirs, visited))
                out_lines.append(f"// --- end #include \"{inc_rel}\" ---")
                continue
        out_lines.append(line)
    return "\n".join(out_lines)


def compile_metal_shaders(
    metal_files: Sequence[str | Path],
    resources_out: str | Path,
    *,
    codegen_dir: str | Path,
    include_dirs: Sequence[str | Path] = (),
    platform: str = "ios",
    deployment_target: str = "16.0",
) -> dict[str, Any]:
    """Bundle preprocessed `.metal` shaders into `default.metal.src` and emit the ObjC `MTLDevice` bridge."""
    files = [Path(p) for p in metal_files if Path(p).is_file()]
    if not files:
        return {"bundled_shader_path": "", "shim_objc_path": "", "shader_count": 0}

    out_dir = Path(resources_out)
    out_dir.mkdir(parents=True, exist_ok=True)
    cgen = Path(codegen_dir)
    cgen.mkdir(parents=True, exist_ok=True)
    inc_paths = [Path(d) for d in include_dirs]

    visited_headers: set[Path] = set()
    chunks: list[str] = ["#include <metal_stdlib>\nusing namespace metal;\n"]
    for mf in files:
        # Per-file visited copy allows shared types header once across the merged unit!
        expanded = _expand_local_metal_includes(mf, inc_paths, visited_headers)
        chunks.append(f"// === Metal Unit: {mf.name} ===\n{expanded}\n")

    merged_src = out_dir / "default.metal.src"
    merged_src.write_text("\n".join(chunks), encoding="utf-8")

    shim_m = cgen / "__apple_cross_metal_shim.m"
    shim_m.write_text(_METAL_OBJC_RUNTIME_SHIM.lstrip(), encoding="utf-8")

    import os

    offline_metallib = ""
    _has_byo_metal = any(
        Path(p).is_file()
        for p in (
            r"C:\Program Files\Metal Developer Tools\ios\bin\metal.exe",
            r"C:\Program Files\Metal Developer Tools\macos\bin\metal.exe",
            "/mnt/c/Program Files/Metal Developer Tools/ios/bin/metal.exe",
            "/mnt/c/Program Files/Metal Developer Tools/macos/bin/metal.exe",
        )
    )
    _force_emit_metallib = os.environ.get("APPLE_CROSS_EMIT_OFFLINE_METALLIB", "").strip() == "1"
    if (
        _force_emit_metallib
        or os.environ.get("APPLE_CROSS_METAL_BIN", "").strip()
        or (_has_byo_metal and os.environ.get("APPLE_CROSS_EMIT_OFFLINE_METALLIB", "").strip() != "0")
    ):
        try:
            from src.rust_core import run_rust_shader_compile

            ml_out = out_dir / "default.metallib"
            rep = run_rust_shader_compile(
                chain="msl-to-metallib",
                input_path=merged_src,
                output_path=ml_out,
                platform=platform,
                deployment_target=deployment_target,
            )
            if isinstance(rep, dict) and ml_out.is_file():
                if bool(rep.get("is_authentic_air")) or _force_emit_metallib:
                    offline_metallib = str(ml_out)
                else:
                    ml_out.unlink(missing_ok=True)
        except Exception:
            offline_metallib = ""

    return {
        "bundled_shader_path": str(merged_src),
        "offline_metallib_path": offline_metallib,
        "shim_objc_path": str(shim_m),
        "shader_count": len(files),
    }


# ---------------------------------------------------------------------------
# 5. CoreML `.mlmodel` / `.mlpackage` Protobuf Parser & Swift Wrapper Generator
# ---------------------------------------------------------------------------


def _iter_protobuf_fields(buf: bytes | memoryview) -> list[tuple[int, int, Any]]:
    """Minimal zero-dependency Protobuf wire decoder yielding `(field_number, wire_type, value)`."""
    pos = 0
    n = len(buf)
    fields: list[tuple[int, int, Any]] = []

    def _read_varint(p: int) -> tuple[int, int]:
        res = 0
        shift = 0
        while p < n:
            b = buf[p]
            p += 1
            res |= (b & 0x7F) << shift
            if not (b & 0x80):
                return (res, p)
            shift += 7
        raise ValueError("Truncated Protobuf varint")

    while pos < n:
        tag, pos = _read_varint(pos)
        fnum = tag >> 3
        wtype = tag & 0x7
        if fnum == 0:
            break
        if wtype == 0:  # Varint
            val, pos = _read_varint(pos)
            fields.append((fnum, wtype, val))
        elif wtype == 1:  # 64-bit
            if pos + 8 > n:
                break
            fields.append((fnum, wtype, bytes(buf[pos : pos + 8])))
            pos += 8
        elif wtype == 2:  # Length-delimited
            ln, pos = _read_varint(pos)
            if pos + ln > n:
                break
            fields.append((fnum, wtype, memoryview(buf)[pos : pos + ln]))
            pos += ln
        elif wtype == 5:  # 32-bit
            if pos + 4 > n:
                break
            fields.append((fnum, wtype, bytes(buf[pos : pos + 4])))
            pos += 4
        else:
            break
    return fields


def _parse_coreml_feature_desc(raw: memoryview) -> tuple[str, str, str]:
    """Return `(feature_name, swift_type, ml_feature_value_expr_kind)` from `CoreML.Specification.FeatureDescription`."""
    fname = ""
    sw_type = "MLFeatureValue"
    kind = "raw"
    for fnum, wtype, val in _iter_protobuf_fields(raw):
        if fnum == 1 and wtype == 2:
            fname = bytes(val).decode("utf-8", errors="replace").strip()
        elif fnum == 3 and wtype == 2:
            is_opt = False
            base_t = "MLFeatureValue"
            base_k = "raw"
            for tfnum, twtype, tval in _iter_protobuf_fields(val):
                if tfnum == 1 and twtype == 2:       # int64Type
                    base_t, base_k = "Int64", "int64"
                elif tfnum == 2 and twtype == 2:     # doubleType
                    base_t, base_k = "Double", "double"
                elif tfnum == 3 and twtype == 2:     # stringType
                    base_t, base_k = "String", "string"
                elif tfnum == 4 and twtype == 2:     # imageType
                    base_t, base_k = "CVPixelBuffer", "image"
                elif tfnum == 5 and twtype == 2:     # multiArrayType
                    base_t, base_k = "MLMultiArray", "multiArray"
                elif tfnum == 6 and twtype == 2:     # dictionaryType
                    base_t, base_k = "[AnyHashable: NSNumber]", "dictionary"
                elif tfnum == 1000 and twtype == 0:  # isOptional
                    is_opt = bool(tval)
            sw_type = f"{base_t}?" if is_opt else base_t
            kind = base_k
    return (fname, sw_type, kind)


def parse_coreml_model_features(model_path: Path) -> tuple[list[tuple[str, str, str]], list[tuple[str, str, str]]]:
    """Extract `(inputs, outputs)` from `.mlmodel` or `.mlpackage`."""
    proto_path = model_path
    if model_path.is_dir() and model_path.suffix.lower() == ".mlpackage":
        candidates = list(model_path.glob("Data/**/model.mlmodel")) + list(model_path.rglob("*.mlmodel"))
        if not candidates:
            return ([], [])
        proto_path = candidates[0]
    raw = proto_path.read_bytes()
    inputs: list[tuple[str, str, str]] = []
    outputs: list[tuple[str, str, str]] = []

    for fnum, wtype, val in _iter_protobuf_fields(memoryview(raw)):
        if fnum == 2 and wtype == 2:  # CoreML.Specification.Model.description (field 2!)
            for dfnum, dwtype, dval in _iter_protobuf_fields(val):
                if dfnum == 1 and dwtype == 2:   # input
                    feat = _parse_coreml_feature_desc(dval)
                    if feat[0]:
                        inputs.append(feat)
                elif dfnum == 10 and dwtype == 2:  # output
                    feat = _parse_coreml_feature_desc(dval)
                    if feat[0]:
                        outputs.append(feat)
    return (inputs, outputs)


def compile_coreml_asset(
    model_path: str | Path,
    resources_out: str | Path,
    *,
    codegen_dir: str | Path,
) -> dict[str, Any]:
    """Bundle `.mlmodel` / `.mlpackage` and synthesize Xcode-compatible `<ModelName>.swift` wrapper."""
    src = Path(model_path)
    out_dir = Path(resources_out)
    out_dir.mkdir(parents=True, exist_ok=True)
    cgen = Path(codegen_dir)
    cgen.mkdir(parents=True, exist_ok=True)

    dst_res = out_dir / src.name
    if src.is_dir():
        if dst_res.exists():
            shutil.rmtree(dst_res)
        shutil.copytree(src, dst_res)
    else:
        shutil.copy2(src, dst_res)

    inputs, outputs = parse_coreml_model_features(src)
    cls_name = re.sub(r"[^A-Za-z0-9_]", "_", src.stem)
    if cls_name[0].isdigit():
        cls_name = "_" + cls_name
    ext_no_dot = src.suffix.lstrip(".")

    def _to_feature_val(pname: str, sw_t: str, kind: str) -> str:
        is_opt = sw_t.endswith("?")
        ref = f"v" if is_opt else f"self.{pname}"
        wrap = {
            "int64": f"MLFeatureValue(int64: {ref})",
            "double": f"MLFeatureValue(double: {ref})",
            "string": f"MLFeatureValue(string: {ref})",
            "image": f"MLFeatureValue(pixelBuffer: {ref})",
            "multiArray": f"MLFeatureValue(multiArray: {ref})",
            "dictionary": f"try? MLFeatureValue(dictionary: {ref})",
        }.get(kind, ref)
        if is_opt:
            return f"if let v = self.{pname} {{ return {wrap} }}; return MLFeatureValue(undefined: .int64)"
        return f"return {wrap}"

    def _from_feature_val(fname: str, sw_t: str, kind: str) -> str:
        base_t = sw_t[:-1] if sw_t.endswith("?") else sw_t
        getter = {
            "int64": f'self.provider.featureValue(for: "{fname}")?.int64Value ?? 0',
            "double": f'self.provider.featureValue(for: "{fname}")?.doubleValue ?? 0.0',
            "string": f'self.provider.featureValue(for: "{fname}")?.stringValue ?? ""',
            "image": f'self.provider.featureValue(for: "{fname}")!.imageBufferValue!',
            "multiArray": f'self.provider.featureValue(for: "{fname}")!.multiArrayValue!',
            "dictionary": f'(self.provider.featureValue(for: "{fname}")?.dictionaryValue as? [AnyHashable: NSNumber]) ?? [:]',
        }.get(kind, f'self.provider.featureValue(for: "{fname}")!')
        if sw_t.endswith("?"):
            opt_getter = {
                "int64": f'self.provider.featureValue(for: "{fname}")?.int64Value',
                "double": f'self.provider.featureValue(for: "{fname}")?.doubleValue',
                "string": f'self.provider.featureValue(for: "{fname}")?.stringValue',
                "image": f'self.provider.featureValue(for: "{fname}")?.imageBufferValue',
                "multiArray": f'self.provider.featureValue(for: "{fname}")?.multiArrayValue',
                "dictionary": f'self.provider.featureValue(for: "{fname}")?.dictionaryValue as? [AnyHashable: NSNumber]',
            }.get(kind, f'self.provider.featureValue(for: "{fname}")')
            return opt_getter
        _ = base_t
        return getter

    lines: list[str] = [
        "// Auto-synthesized CoreML Swift interface (Xcode coremlc compatible)",
        "import Foundation",
        "import CoreML",
        "import CoreVideo",
        "",
        f"public final class {cls_name}Input: MLFeatureProvider {{",
    ]
    for fn, st, _k in inputs:
        lines.append(f"    public var {fn}: {st}")
    init_params = ", ".join(f"{fn}: {st}" for fn, st, _k in inputs)
    lines.append(f"    public init({init_params}) {{")
    for fn, _st, _k in inputs:
        lines.append(f"        self.{fn} = {fn}")
    lines.append("    }")
    names_lit = ", ".join(f'"{fn}"' for fn, _, _ in inputs)
    lines.append(f"    public var featureNames: Set<String> {{ [{names_lit}] }}")
    lines.append("    public func featureValue(for featureName: String) -> MLFeatureValue? {")
    lines.append("        switch featureName {")
    for fn, st, k in inputs:
        lines.append(f'        case "{fn}": {_to_feature_val(fn, st, k)}')
    lines.append("        default: return nil")
    lines.append("        }")
    lines.append("    }")
    lines.append("}")
    lines.append("")

    lines.append(f"public final class {cls_name}Output: MLFeatureProvider {{")
    lines.append("    private let provider: MLFeatureProvider")
    lines.append("    public init(features: MLFeatureProvider) { self.provider = features }")
    lines.append("    public var featureNames: Set<String> { self.provider.featureNames }")
    lines.append("    public func featureValue(for featureName: String) -> MLFeatureValue? { self.provider.featureValue(for: featureName) }")
    for fn, st, k in outputs:
        lines.append(f"    public var {fn}: {st} {{ {_from_feature_val(fn, st, k)} }}")
    lines.append("}")
    lines.append("")

    lines.extend(
        [
            f"public final class {cls_name} {{",
            "    public let model: MLModel",
            "    public class var urlOfModelInThisBundle: URL {",
            f'        let bundle = Bundle(for: {cls_name}.self)',
            f'        if let compiled = bundle.url(forResource: "{src.stem}", withExtension: "mlmodelc") {{ return compiled }}',
            f'        let rawURL = bundle.url(forResource: "{src.stem}", withExtension: "{ext_no_dot}")!',
            "        let fm = FileManager.default",
            "        let cacheBase = (try? fm.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)) ?? fm.temporaryDirectory",
            f'        let cachedURL = cacheBase.appendingPathComponent("{src.stem}.mlmodelc")',
            "        if fm.fileExists(atPath: cachedURL.path) { return cachedURL }",
            "        if let tmpCompiled = try? MLModel.compileModel(at: rawURL) {",
            "            _ = try? fm.replaceItemAt(cachedURL, withItemAt: tmpCompiled)",
            "            if fm.fileExists(atPath: cachedURL.path) { return cachedURL }",
            "            return tmpCompiled",
            "        }",
            "        return rawURL",
            "    }",
            "    public init(model: MLModel) { self.model = model }",
            "    public convenience init(configuration: MLModelConfiguration = MLModelConfiguration()) throws {",
            "        try self.init(contentsOf: Self.urlOfModelInThisBundle, configuration: configuration)",
            "    }",
            "    public convenience init(contentsOf modelURL: URL, configuration: MLModelConfiguration = MLModelConfiguration()) throws {",
            "        try self.init(model: MLModel(contentsOf: modelURL, configuration: configuration))",
            "    }",
            f"    public func prediction(input: {cls_name}Input, options: MLPredictionOptions = MLPredictionOptions()) throws -> {cls_name}Output {{",
            "        let outFeatures = try model.prediction(from: input, options: options)",
            f"        return {cls_name}Output(features: outFeatures)",
            "    }",
        ]
    )
    if inputs:
        call_args = ", ".join(f"{fn}: {fn}" for fn, _, _ in inputs)
        lines.append(
            f"    public func prediction({init_params}) throws -> {cls_name}Output {{"
        )
        lines.append(f"        try self.prediction(input: {cls_name}Input({call_args}))")
        lines.append("    }")
    lines.append("}")
    lines.append("")

    sw_file = cgen / f"{cls_name}+CoreMLGenerated.swift"
    sw_file.write_text("\n".join(lines), encoding="utf-8")
    return {
        "bundled_model_path": str(dst_res),
        "generated_swift_file": str(sw_file),
        "inputs": [fn for fn, _, _ in inputs],
        "outputs": [fn for fn, _, _ in outputs],
    }


# ---------------------------------------------------------------------------
# 6. Siri / WidgetKit `.intentdefinition` Plist Compiler (Replaces `intentbuilderc`)
# ---------------------------------------------------------------------------

_INTENT_PARAM_SWIFT_TYPES: dict[str, str] = {
    "String": "String?",
    "Integer": "NSNumber?",
    "Decimal": "NSNumber?",
    "Boolean": "NSNumber?",
    "DateComponents": "DateComponents?",
    "URL": "URL?",
    "CurrencyAmount": "INCurrencyAmount?",
    "Person": "INPerson?",
    "File": "INFile?",
}


def compile_intentdefinition_asset(
    intent_path: str | Path,
    resources_out: str | Path,
    *,
    codegen_dir: str | Path,
) -> dict[str, Any]:
    """Parse `.intentdefinition` plist and synthesize `INIntent`, `INIntentResponse`, and `INEnum` Swift sources."""
    src = Path(intent_path)
    out_dir = Path(resources_out)
    out_dir.mkdir(parents=True, exist_ok=True)
    cgen = Path(codegen_dir)
    cgen.mkdir(parents=True, exist_ok=True)

    shutil.copy2(src, out_dir / src.name)
    plist_data = plistlib.loads(src.read_bytes())
    prefix = str(plist_data.get("INIntentClassPrefix") or "").strip()

    lines: list[str] = [
        "// Auto-synthesized SiriKit / WidgetKit Intent definitions",
        "import Foundation",
        "import Intents",
        "",
    ]

    enum_names: dict[str, str] = {}
    for enum_obj in plist_data.get("INEnums") or []:
        if not isinstance(enum_obj, dict):
            continue
        raw_ename = str(enum_obj.get("INEnumName") or "").strip()
        if not raw_ename:
            continue
        full_ename = f"{prefix}{raw_ename}"
        enum_names[raw_ename] = full_ename
        lines.append(f"@objc public enum {full_ename}: Int {{")
        lines.append("    case unknown = 0")
        for idx, val_obj in enumerate(enum_obj.get("INEnumValues") or [], start=1):
            if not isinstance(val_obj, dict):
                continue
            vname = str(val_obj.get("INEnumValueName") or f"case{idx}").strip()
            vidx = int(val_obj.get("INEnumValueIndex", idx))
            if vidx == 0:
                continue
            safe_v = vname[0].lower() + vname[1:]
            lines.append(f"    case {safe_v} = {vidx}")
        lines.append("}")
        lines.append("")

    intent_classes: list[str] = []
    for intent_obj in plist_data.get("INIntents") or []:
        if not isinstance(intent_obj, dict):
            continue
        iname = str(intent_obj.get("INIntentName") or "").strip()
        if not iname:
            continue
        cls_name = f"{prefix}{iname}Intent"
        resp_name = f"{prefix}{iname}IntentResponse"
        code_enum = f"{prefix}{iname}IntentResponseCode"
        intent_classes.append(cls_name)

        lines.append(f"@objc({cls_name})")
        lines.append(f"public class {cls_name}: INIntent {{")
        for param_obj in intent_obj.get("INIntentParameters") or []:
            if not isinstance(param_obj, dict):
                continue
            pname = str(param_obj.get("INIntentParameterName") or "").strip()
            if not pname:
                continue
            ptype = str(param_obj.get("INIntentParameterType") or "String").strip()
            is_mult = bool(param_obj.get("INIntentParameterSupportsMultipleValues", False))
            if ptype == "Enum":
                eref = str(param_obj.get("INIntentParameterEnumType") or "").strip()
                enum_sw = enum_names.get(eref, f"{prefix}{eref}")
                lines.append(f"    @NSManaged public var {pname}: {enum_sw}")
            else:
                sw_t = _INTENT_PARAM_SWIFT_TYPES.get(ptype, "AnyObject?")
                if is_mult:
                    elem_t = sw_t[:-1] if sw_t.endswith("?") else sw_t
                    sw_t = f"[{elem_t}]?"
                lines.append(f"    @NSManaged public var {pname}: {sw_t}")
        lines.append("}")
        lines.append("")

        lines.extend(
            [
                f"@objc public enum {code_enum}: Int {{",
                "    case unspecified = 0",
                "    case ready = 1",
                "    case continueInApp = 2",
                "    case inProgress = 3",
                "    case success = 4",
                "    case failure = 5",
                "    case failureRequiringAppLaunch = 6",
                "}",
                "",
                f"@objc({resp_name})",
                f"public class {resp_name}: INIntentResponse {{",
                f"    private var _code: {code_enum} = .unspecified",
                f"    @objc public var code: {code_enum} {{ _code }}",
                f"    @objc public init(code: {code_enum}, userActivity: NSUserActivity?) {{",
                "        super.init()",
                "        self._code = code",
                "        self.userActivity = userActivity",
                "    }",
                "    public required init?(coder: NSCoder) { super.init(coder: coder) }",
                "}",
                "",
            ]
        )

    out_swift = cgen / f"{src.stem}+IntentsGenerated.swift"
    out_swift.write_text("\n".join(lines), encoding="utf-8")
    return {
        "bundled_intent_path": str(out_dir / src.name),
        "generated_swift_file": str(out_swift),
        "intent_classes": intent_classes,
    }
