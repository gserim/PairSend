use pairsend_core::paths::sanitize;

#[test]
fn normal_adlar_degismez() {
    for ok in ["foto.jpg", "Klasör/alt klasör/ödev son (2).docx", ".gitignore", "COMPUTER.txt"] {
        assert_eq!(sanitize(ok).unwrap().join("/"), ok);
    }
}

#[test]
fn sorunlu_adlar_zararsiz_hale_getirilir() {
    let one = |s: &str| sanitize(s).unwrap().join("/");
    assert_eq!(one("a:b?.txt"), "a_b_.txt");
    assert_eq!(one("CON"), "_CON");
    assert_eq!(one("nul.tar.gz"), "_nul.tar.gz");
    assert_eq!(one("COM1.txt"), "_COM1.txt");
    assert_eq!(one("gizli. . ."), "gizli");
    assert_eq!(one("foto\u{202E}gpj.exe"), "foto_gpj.exe");
    let long = one(&format!("{}.jpg", "ü".repeat(300)));
    assert!(long.len() <= 200 && long.ends_with(".jpg"));
}

#[test]
fn kacis_girisimleri_reddedilir() {
    for bad in ["", "..", ".", "/mutlak", "a/", "a/../b", "a\\b", "a\0b"] {
        assert!(sanitize(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn calistirilabilir_dosyalar_taninir() {
    for name in ["a.exe", "klasor/b.APK", "c.pdf.scr", "d.sh", "e.html", "f.docm", "g.dll"] {
        assert!(pairsend_core::paths::is_program(name), "{name}");
    }
    for name in ["a.jpg", "a.pdf", "exe", "a.exe/not.txt", "film.mp4", "a.zip"] {
        assert!(!pairsend_core::paths::is_program(name), "{name}");
    }
}
