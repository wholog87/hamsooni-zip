#!/usr/bin/env python3
"""스토어 꾸러미 검사 자체의 시험: python3 -m unittest tools/store/test_store_check.py"""
import importlib.util, io, pathlib, re, shutil, tempfile, unittest

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("msix", HERE / "make-store-msix.py")
msix = importlib.util.module_from_spec(spec)
spec.loader.exec_module(msix)
_DROP = msix.drop_strings()
msix.drop_strings = lambda: _DROP


def check(data: bytes):
    with tempfile.NamedTemporaryFile(suffix=".exe", delete=False) as f:
        f.write(data)
    try:
        msix.verify_store_exe(pathlib.Path(f.name))
    finally:
        pathlib.Path(f.name).unlink()


class StoreCheck(unittest.TestCase):
    def test_localized_name_needs_matching_pri(self):
        m = '<DisplayName>ms-resource:AppDisplayName</DisplayName>'
        with self.assertRaises(SystemExit):
            msix.verify_pri(m, None)
        with self.assertRaises(SystemExit):
            msix.verify_pri(m, b"mrm_pri2" + "AppDisplayName".encode("utf-16-le"))
        good = b"mrm_pri2" + "".join([msix.NAME, "AppDisplayName", "햄순이zip", "Hamsooni Zip"]).encode("utf-16-le")
        msix.verify_pri(m, good)
        msix.verify_pri("<DisplayName>Hamsooni Zip</DisplayName>", None)

    def test_plain_manifest_keeps_english_name(self):
        self.assertIn("<DisplayName>Hamsooni Zip</DisplayName>", msix.manifest_text("x64", "1.0.1.0"))

    def test_clean_store_marker_passes(self):
        check(b"MZ edition:store ")

    def test_portable_marker_fails(self):
        with self.assertRaises(SystemExit):
            check(b"MZ edition:portable ")

    def test_missing_marker_fails(self):
        with self.assertRaises(SystemExit):
            check(b"MZ nothing")

    def test_forbidden_tokens_fail_in_utf8_and_utf16(self):
        for tok in msix.FORBIDDEN_TOKENS:
            for enc in ("utf-8", "utf-16-le"):
                with self.assertRaises(SystemExit, msg=tok):
                    check(b"MZ edition:store " + tok.encode(enc))

    def test_portable_texts_fail_in_every_language(self):
        texts = [t for t, shared in msix.drop_strings() if not shared and len(t) > 12]
        self.assertGreater(len(texts), 100)
        for t in texts[:: max(1, len(texts) // 40)]:
            with self.assertRaises(SystemExit, msg=t):
                check(b"MZ edition:store " + t.encode())

    def test_drop_list_covers_all_languages(self):
        langs_seen = {any(ord(c) > 0x3000 for c in t) for t, _ in msix.drop_strings()}
        self.assertIn(True, langs_seen)

    def payload(self, arch="x64", manifest=None):
        m = manifest or msix.manifest_text(arch, "1.0.1.0")
        mz = b"MZ" + bytes(0x3A) + (0x40).to_bytes(4, "little") + b"PE\0\0" + msix.PE_MACHINE[arch].to_bytes(2, "little") + bytes(16)
        return [("AppxManifest.xml", m.encode()), ("hamsooni-zip.exe", b"x"), (msix.DLL, mz)] + msix.menu_files() + msix.logos() + msix.seed_logos()

    def test_payload_ok_for_both_arches(self):
        for a in ("x64", "arm64"):
            msix.verify_payload(self.payload(a), a)

    def test_payload_rejects_strays(self):
        with self.assertRaises(SystemExit):
            msix.verify_payload(self.payload() + [("hz-ctx.dll", b"x")])
        with self.assertRaises(SystemExit):
            msix.verify_payload(self.payload() + [("shellext.txt", b"x")])

    def test_payload_needs_every_manifest_piece(self):
        good = msix.manifest_text("x64", "1.0.1.0")
        for piece in ("windows.appExecutionAlias", "windows.fileTypeAssociation", "windows.fileExplorerContextMenus", "windows.comServer", "<com:SurrogateServer", 'Path="hz-shellext.dll"', 'ItemType Type="Directory"'):
            with self.assertRaises(SystemExit, msg=piece):
                msix.verify_payload(self.payload(manifest=good.replace(piece, "x")), "x64")

    def test_payload_clsid_must_match_everywhere(self):
        good = msix.manifest_text("x64", "1.0.1.0")
        bad = good.replace(f'Class Id="{msix.CLSID}"', 'Class Id="00000000-0000-0000-0000-000000000000"')
        with self.assertRaises(SystemExit):
            msix.verify_payload(self.payload(manifest=bad), "x64")

    def test_payload_rejects_unsigned_and_sparse_constructs(self):
        good = msix.manifest_text("x64", "1.0.1.0")
        for extra in ("AllowUnsigned", "uap10:AllowExternalContent", "unvirtualizedResources", "uap10:TrustLevel"):
            with self.assertRaises(SystemExit, msg=extra):
                msix.verify_payload(self.payload(manifest=good.replace("</Package>", f"<!-- {extra} --></Package>")), "x64")

    def test_payload_dll_must_exist_and_match_arch(self):
        p = [x for x in self.payload() if x[0] != msix.DLL]
        with self.assertRaises(SystemExit):
            msix.verify_payload(p, "x64")
        with self.assertRaises(SystemExit):
            msix.verify_payload(self.payload("arm64"), "x64")

    def test_payload_needs_all_twelve_menu_languages(self):
        p = [x for x in self.payload() if x[0] != "shellext-vi.txt"]
        with self.assertRaises(SystemExit):
            msix.verify_payload(p, "x64")
        p = [(n, d.replace(b"v.test=", b"v.x=") if n == "shellext-ja.txt" else d) for n, d in self.payload()]
        with self.assertRaises(SystemExit):
            msix.verify_payload(p, "x64")

    def test_menu_files_cover_twelve_languages_and_all_verbs(self):
        files = dict(msix.menu_files())
        self.assertEqual(len(files), 12)
        seen = set()
        for name, data in files.items():
            rows = dict(l.split("=", 1) for l in data.decode().splitlines())
            self.assertEqual([k for k in rows if k.startswith("v.")], [f"v.{v}" for v in msix.lib_verbs()], name)
            seen.add(rows["v.extract-here"])
        self.assertEqual(len(seen), 12)

    def test_menu_matches_dll_source_and_portable_labels(self):
        self.assertEqual(msix.lib_clsid(), msix.CLSID)
        self.assertEqual(msix.lib_verbs(), [v for v, _ in msix.MENU_VERBS])
        portable = (msix.ROOT / "src/win11menu.rs").read_text(encoding="utf-8")
        tone = (msix.ROOT / "src/tone.rs").read_text(encoding="utf-8")
        for v, k in msix.MENU_VERBS:
            # 포터블 메뉴는 글을 그대로 쓰거나 tone.rs 의 상수(crate::tone::NAME)로 쓴다
            const = re.search(rf'pub const (\w+): &str = "{re.escape(k)}";', tone)
            literal = f'("{v}", "{k}")' in portable
            by_const = bool(const) and f'("{v}", crate::tone::{const.group(1)})' in portable
            self.assertTrue(literal or by_const, f"포터블 메뉴에 {v}={k} 가 없어요")
        dev = (msix.ROOT / "assets/shellext/AppxManifest-dev.xml").read_text(encoding="utf-8")
        self.assertEqual(dev.count(msix.CLSID), 3)
        self.assertNotIn('ItemType Type="Directory\\Background"', dev)
        self.assertNotIn('ItemType Type="Directory\\Background"', msix.manifest_text("x64", "1.0.1.0"))

    def test_manifest_has_alias_file_types_and_context_menu(self):
        m = msix.manifest_text("x64", "1.0.1.0")
        self.assertIn('Alias="hamsooni-zip.exe"', m)
        for e in (".zip", ".7z", ".rar", ".iso"):
            self.assertIn(f"<uap:FileType>{e}</uap:FileType>", m)
        self.assertIn("windows.fileExplorerContextMenus", m)
        self.assertIn(f'<com:Class Id="{msix.CLSID}" Path="hz-shellext.dll"', m)
        self.assertNotIn("AllowUnsigned", m)
        self.assertNotIn("uap10", m)

    def test_manifest_splits_file_types_by_icon_group_with_seed_logo(self):
        m = msix.manifest_text("x64", "1.0.1.0")
        self.assertNotIn('Name="hamsoonizip">', m)
        names = re.findall(r'<uap:FileTypeAssociation Name="([^"]+)">', m)
        groups = [(g, exts) for g, exts in msix.used_seed_groups()]
        self.assertEqual(names, [f"hamsoonizip.{g}" for g, _ in groups])
        self.assertEqual(names, [
            "hamsoonizip.zip", "hamsoonizip.7z", "hamsoonizip.rar", "hamsoonizip.iso",
            "hamsoonizip.tar", "hamsoonizip.arc", "hamsoonizip.gz", "hamsoonizip.xz", "hamsoonizip.zst",
        ])
        for g, exts in groups:
            self.assertIn(f"<uap:Logo>Assets/{msix.seed_asset(g)}.png</uap:Logo>", m)
            for e in exts:
                self.assertEqual(msix.icon_group(e), g, e)
        got = re.findall(r"<uap:FileType>\.([a-z0-9]+)</uap:FileType>", m)
        self.assertEqual(sorted(got), sorted(msix.listed_exts()))
        self.assertEqual(len(got), len(set(got)))
        src = (msix.ROOT / "src/desktop.rs").read_text(encoding="utf-8")
        split = re.search(r"pub const SPLIT_EXTS: &\[&str\] = &\[(.*?)\];", src, re.S).group(1)
        for e in re.findall(r'"([a-z0-9]+)"', split):
            self.assertNotIn(f"<uap:FileType>.{e}</uap:FileType>", m)
        port = (msix.ROOT / "src/desktop/portable.rs").read_text(encoding="utf-8")
        block = re.search(r"const ICON_GROUPS: &\[\(&str, i32\)\] = &\[(.*?)\];", port, re.S).group(1)
        self.assertEqual([g for g, _ in msix.SEED_ICO], re.findall(r'"([a-z0-9]+)"', block))

    def test_seed_logo_files_match_ico_sizes_and_payload_names(self):
        files = dict(msix.seed_logos())
        from PIL import Image
        import io
        for g, ico in msix.SEED_ICO:
            if g not in dict(msix.used_seed_groups()):
                for n in files:
                    self.assertNotIn(msix.seed_asset(g), n)
                continue
            stem = msix.seed_asset(g)
            self.assertTrue(msix.PAYLOAD_OK.match(f"Assets/{stem}.png"), stem)
            with Image.open(msix.ROOT / "assets/icons" / ico) as im:
                im.size = (16, 16)
                pix16 = im.convert("RGBA").tobytes()
                im.size = (256, 256)
                pix256 = im.convert("RGBA").resize((16, 16), Image.Resampling.NEAREST).tobytes()
            self.assertNotEqual(pix16, pix256, g)
            with Image.open(io.BytesIO(files[f"Assets/{stem}.targetsize-16.png"])) as got:
                self.assertEqual(got.convert("RGBA").tobytes(), pix16)
            self.assertEqual(files[f"Assets/{stem}.png"], files[f"Assets/{stem}.targetsize-256.png"])
            self.assertEqual(
                files[f"Assets/{stem}.targetsize-16.png"],
                files[f"Assets/{stem}.targetsize-16_altform-unplated.png"],
            )
            for s in msix.SEED_SIZES:
                n = f"Assets/{stem}.targetsize-{s}.png"
                self.assertTrue(msix.PAYLOAD_OK.match(n), n)
                self.assertTrue(msix.PAYLOAD_OK.match(f"Assets/{stem}.targetsize-{s}_altform-unplated.png"))
        self.assertFalse(msix.PAYLOAD_OK.match("Assets/fmt-zip.ico"))
        self.assertFalse(msix.PAYLOAD_OK.match("Assets/SeedZip.scale-100.png"))

    def test_payload_rejects_manifest_without_seed_logo_file(self):
        p = [(n, d) for n, d in self.payload() if not n.startswith("Assets/Seed")]
        with self.assertRaises(SystemExit):
            msix.verify_payload(p, "x64")

    def test_store_drop_list_is_fresh_and_every_line_is_a_key(self):
        """_store_drop.txt 가 낡으면 포터블 전용 글이 스토어 exe 에 남고, 이 파일을 읽는 검사는 KeyError 로 멈춘다 (역슬래시 표기 차이도 같은 증상)"""
        sk = importlib.util.spec_from_file_location("storekeys", HERE / "storekeys.py")
        mod = importlib.util.module_from_spec(sk)
        sk.loader.exec_module(mod)
        keys = set((msix.ROOT / "lang/_keys.txt").read_text(encoding="utf-8").splitlines())
        cur = (msix.ROOT / "lang/_store_drop.txt").read_text(encoding="utf-8").splitlines()
        self.assertEqual([k for k in cur if k not in keys], [])
        self.assertEqual(cur, mod.drop_keys(), "python3 tools/store/storekeys.py gen")

    def test_menu_text_has_every_dll_verb_including_tidy_find_and_folder_background(self):
        for name, data in msix.menu_files():
            rows = dict(l.split("=", 1) for l in data.decode().splitlines())
            self.assertTrue(rows.get("v.tidy-find"), name)
        self.assertIn("tidy-find", msix.lib_verbs())

    # Microsoft 문서·Windows SDK XSD(AppxManifestTypes.xsd) 규칙: FTA 이름 [-_.a-z0-9]+ 1~64자, 로고는 .png/.jpg/.jpeg 로 끝남,
    # 확장자 \.[^.\\]+ 64자 이하, 연결 하나에 확장자 1000개 이하, 같은 확장자를 두 연결에 넣을 수 없음
    # 윈도우가 예약한 확장자(learn.microsoft.com "Reserved file and URI scheme names in Windows", 2025-02-11)는 등록해도 무시된다:
    # 우리 목록에서는 .zip(내장 앱 몫) .jar .cab .vhd(운영체제 몫)
    RESERVED_IGNORED = {"zip", "jar", "cab", "vhd"}

    def test_file_type_associations_follow_schema_limits(self):
        m = msix.manifest_text("x64", "1.0.1.0")
        seen = []
        for name, body in re.findall(r'<uap:FileTypeAssociation Name="([^"]*)">(.*?)</uap:FileTypeAssociation>', m, re.S):
            self.assertRegex(name, r"^[-_.a-z0-9]{1,64}$")
            logo = re.search(r"<uap:Logo>([^<]*)</uap:Logo>", body).group(1)
            self.assertRegex(logo, r"^[^<>:\"|?*/\\][^<>:\"|?*]*[^<>:\"|?*/\\]\.(png|jpg|jpeg)$")
            self.assertFalse("/" in logo and "\\" in logo, "경로에 / 와 \\ 를 섞을 수 없어요")
            exts = re.findall(r"<uap:FileType>(\.[^<]*)</uap:FileType>", body)
            self.assertTrue(1 <= len(exts) <= 1000)
            for e in exts:
                self.assertRegex(e, r"^\.[^.\\]{1,63}$")
            seen += exts
        self.assertEqual(len(seen), len(set(seen)), "같은 확장자가 두 연결에 있어요")
        self.assertEqual(set(seen), {"." + e for e in msix.listed_exts()})

    def test_reserved_extensions_in_manifest_are_exactly_the_known_ignored_ones(self):
        got = {e for e in msix.listed_exts() if e in self.RESERVED_IGNORED}
        self.assertEqual(got, self.RESERVED_IGNORED, "예약 확장자 목록이 바뀌면 스토어에서 되는 일·안내 글을 다시 보세요")
        src = (msix.ROOT / "src/desktop.rs").read_text(encoding="utf-8")
        block = re.search(r"pub const STORE_RESERVED_EXTS: &\[&str\] = &\[(.*?)\];", src, re.S).group(1)
        self.assertEqual(set(re.findall(r'"([a-z0-9]+)"', block)), self.RESERVED_IGNORED, "앱 화면의 🔒 형식과 같아야 해요")

    def test_exe_still_may_not_carry_registration_code(self):
        for tok in ("Add-AppxPackage", "AllowUnsigned", "hz-shellext"):
            with self.assertRaises(SystemExit, msg=tok):
                check(b"MZ edition:store " + tok.encode())


class SeedIconAbuse(unittest.TestCase):
    """씨 그림·확장자·ico 가 이상해졌을 때 검사가 멈추는지 (멈춰야 하는 것만; 확장자 추가·삭제는 일관되면 통과해야 함)"""

    @classmethod
    def setUpClass(cls):
        cls.menu = msix.menu_files()
        cls.logos = msix.logos()
        cls.seed = msix.seed_logos()

    def payload(self, seed=None, root=None):
        m = msix.manifest_text("x64", "1.0.1.0")
        mz = b"MZ" + bytes(0x3A) + (0x40).to_bytes(4, "little") + b"PE\0\0" + msix.PE_MACHINE["x64"].to_bytes(2, "little") + bytes(16)
        return [("AppxManifest.xml", m.encode()), ("hamsooni-zip.exe", b"x"), (msix.DLL, mz)] + self.menu + self.logos + (self.seed if seed is None else seed)

    def png(self, size, mode="RGBA", fmt="PNG"):
        from PIL import Image
        b = io.BytesIO()
        Image.new(mode, (size, size), (200, 50, 50, 255) if mode == "RGBA" else (200, 50, 50)).save(b, fmt)
        return b.getvalue()

    def swap(self, name, data):
        return [(n, data if n == name else d) for n, d in self.seed]

    def stops(self, seed=None, **kw):
        with self.assertRaises(SystemExit):
            msix.verify_payload(self.payload(seed), "x64")

    def test_missing_or_odd_seed_files_stop(self):
        z = "Assets/SeedZip"
        cases = {
            "기본 PNG 빠짐": [(n, d) for n, d in self.seed if n != f"{z}.png"],
            "크기 하나 빠짐": [(n, d) for n, d in self.seed if n != f"{z}.targetsize-48.png"],
            "unplated 하나 빠짐": [(n, d) for n, d in self.seed if n != "Assets/SeedXz.targetsize-16_altform-unplated.png"],
            "그룹 전체 빠짐": [(n, d) for n, d in self.seed if not n.startswith("Assets/SeedRar")],
            "빈 파일": self.swap(f"{z}.targetsize-32.png", b""),
            "JPEG 내용": self.swap(f"{z}.targetsize-32.png", self.png(32, "RGB", "JPEG")),
            "크기 틀림(48 자리에 16)": self.swap(f"{z}.targetsize-48.png", self.png(16)),
            "기본 PNG가 256이 아님": self.swap(f"{z}.png", self.png(48)),
            "투명 없는 RGB": self.swap(f"{z}.targetsize-64.png", self.png(64, "RGB")),
            "덤 크기 이름": self.seed + [(f"{z}.targetsize-20.png", self.png(20))],
            "같은 이름 두 번": self.seed + [(f"{z}.png", self.png(256))],
            "다른 그룹과 똑같은 그림": [(n, dict(self.seed)[n.replace("SeedXz", "SeedZip")] if n.startswith("Assets/SeedXz") else d) for n, d in self.seed],
            "전부 채워진 네모": self.swap(f"{z}.png", self.png(256)),
        }
        for name, seed in cases.items():
            with self.subTest(name):
                self.stops(seed)

    def with_root(self, edit):
        root = pathlib.Path(tempfile.mkdtemp())
        try:
            (root / "assets").mkdir()
            shutil.copytree(msix.ROOT / "assets/icons", root / "assets/icons")
            (root / "src").mkdir()
            shutil.copy(msix.ROOT / "src/desktop.rs", root / "src/desktop.rs")
            edit(root)
            real, msix.ROOT = msix.ROOT, root
            try:
                return msix.listed_exts(), msix.seed_logos()
            finally:
                msix.ROOT = real
        finally:
            shutil.rmtree(root, ignore_errors=True)

    def test_changed_ico_stops_or_is_caught_by_payload_check(self):
        from PIL import Image
        def no24(r):
            with Image.open(r / "assets/icons/fmt-zip.ico") as im:
                keep = [s for s in sorted(im.info["sizes"]) if s != (24, 24)]
                im.size = (256, 256)
                big = im.convert("RGBA")
            big.save(r / "assets/icons/fmt-zip.ico", sizes=keep)
        def garbage(r):
            (r / "assets/icons/fmt-zip.ico").write_bytes(b"garbage" * 50)
        def same_as_7z(r):
            shutil.copy(r / "assets/icons/fmt-7z.ico", r / "assets/icons/fmt-zip.ico")
        def all_red(r):
            Image.new("RGBA", (256, 256), (255, 0, 0, 255)).save(r / "assets/icons/fmt-zip.ico", sizes=[(s, s) for s in msix.SEED_SIZES])
        for name, edit in (("24px 없어짐", no24), ("쓰레기", garbage), ("7z 와 같아짐", same_as_7z), ("빨간 네모", all_red)):
            with self.subTest(name):
                try:
                    _, seed = self.with_root(edit)
                except (SystemExit, Exception):
                    continue
                self.stops(seed)

    def test_extension_list_typos_stop_and_consistent_edits_pass(self):
        def edited(fn):
            return self.with_root(lambda r: (r / "src/desktop.rs").write_text(fn((r / "src/desktop.rs").read_text(encoding="utf-8")), encoding="utf-8"))
        head = "pub const EXTS: &[&str] = &["
        for name, fn in (("대문자", lambda t: t.replace(head, head + '"ZIPX2", ', 1)), ("점", lambda t: t.replace(head, head + '"tar.gz", ', 1)), ("겹침", lambda t: t.replace(head, head + '"rar", ', 1))):
            with self.subTest(name):
                with self.assertRaises(AssertionError):
                    edited(fn)
        exts, seed = edited(lambda t: t.replace(head, head + '"zzz9x", ', 1))
        self.assertIn("zzz9x", exts)


if __name__ == "__main__":
    unittest.main()
