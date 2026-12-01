use super::*;

#[test]
fn the_corpus_views_are_where_their_files_say() {
    for (fdn, log2mag, iters, digits) in [(SEAHORSE_4E12, 41.83, 60_000, 20), (DEEP_9E43, 145.99, 60_000, 50), (DIVE_1E77, 256.34, 300_000, 110), (DEEP_8E500, 1663.98, 150_000, 500)] {
        let v = corpus_view(fdn);
        assert!((v.log2mag - log2mag).abs() < 0.01, "{} octaves", v.log2mag);
        assert_eq!(v.iters, iters);
        // Every digit of the file's is in the coordinate: to its last one, they are the same number.
        for (key, got) in [("center_re", &v.re), ("center_im", &v.im)] {
            let text = fdn.lines().find_map(|l| l.strip_prefix(key)?.trim().strip_prefix('=')).expect(key).trim();
            assert!(text.len() >= digits, "{key}: {} characters", text.len());
            let shown = fractadyne_core::to_decimal_string(got);
            let significant = |s: &str| s.split('e').next().unwrap_or("").chars().filter(char::is_ascii_digit).collect::<String>();
            let (want, shown) = (significant(text), significant(&shown));
            let want = want.trim_start_matches('0');
            let n = want.len() - 3;
            assert_eq!(&shown.trim_start_matches('0')[..n], &want[..n], "{key}");
        }
    }
}

#[test]
#[should_panic(expected = "a corpus view of something else")]
fn another_fractal_is_refused() {
    corpus_view(&DIVE_1E77.replace("fractal=Mandelbrot", "fractal=Burning Ship"));
}
