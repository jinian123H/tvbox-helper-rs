use std::time::Instant;

use tvbox_helper::bundle::sha256_hex;
use tvbox_helper::extract::{extract_jar_url, plan_links, replace_jar};

fn sample() -> String {
    let mut parts = vec![
        "spider: 'img+https://cdn.example.test/fty.jar'".to_owned(),
        "sites: [".to_owned(),
    ];
    for i in 0..200 {
        parts.push(format!(
            "{{api: 'https://cdn.example.test/lib/resource_{i}.js', name: 'site_{i}'}},"
        ));
    }
    parts.push("]".to_owned());
    parts.join("\n")
}

fn main() {
    let text = sample();
    let large = text.repeat(80);

    let start = Instant::now();
    for _ in 0..1000 {
        let base = "https://cdn.example.test/root/config.js";
        let jar = extract_jar_url(&text, base);
        assert!(jar.is_some());
        let plan = plan_links(&text, base);
        assert_eq!(plan.urls().len(), 200);
        let replaced = replace_jar(&text, "fty.jar");
        let _ = plan.replace(&replaced, &[]);
    }
    let extract_ms = start.elapsed().as_secs_f64() * 1000.0;

    let start = Instant::now();
    for _ in 0..200 {
        let _ = sha256_hex(&large);
    }
    let hash_ms = start.elapsed().as_secs_f64() * 1000.0;

    println!(
        "{{\n  \"extractReplace_1000_ms\": {:.2},\n  \"sha256_1MBx200_ms\": {:.2},\n  \"bytes\": {}\n}}",
        extract_ms,
        hash_ms,
        large.len()
    );
}
