//! The packed model against its maker's, before any rounding: the same words, and
//! vectors close to its own. Needs the model: `ALEPH_MODEL=/path/to/the.emb cargo test -p aleph-meaning`.

use aleph_meaning::Model;
use serde_json::Value;

#[test]
fn a_text_means_what_it_meant_before_packing() {
    let Some(path) = std::env::var_os("ALEPH_MODEL") else {
        eprintln!("ALEPH_MODEL isn't set, so the model wasn't tested");
        return;
    };
    let mut model = Model::open(path.as_ref(), 4).unwrap();
    let rows: Vec<Value> = serde_json::from_str(include_str!("meanings.json")).unwrap();
    let texts: Vec<&str> = rows.iter().map(|r| r["text"].as_str().unwrap()).collect();
    for r in &rows {
        let ids: Vec<u32> = r["ids"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as u32).collect();
        assert_eq!(model.words(r["text"].as_str().unwrap()), ids, "{}", r["text"]);
    }
    let alone: Vec<Vec<f32>> = texts.iter().map(|t| model.embed(&[t]).unwrap().remove(0)).collect();
    let together = model.embed(&texts).unwrap();
    let mut all = 0.0;
    for ((r, a), b) in rows.iter().zip(&alone).zip(&together) {
        let was: Vec<f32> = r["vector"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect();
        let near = |v: &[f32]| v.iter().zip(&was).map(|(x, y)| x * y).sum::<f32>();
        println!("{:.5} {:.5} {}", near(a), near(b), r["text"]);
        // The rounding costs a short text with rare words the most.
        assert!(near(a) > 0.8, "{} alone: {}", r["text"], near(a));
        assert!((near(a) - near(b)).abs() < 0.01, "{} with others: {}", r["text"], near(b));
        all += near(a);
    }
    assert!(all / rows.len() as f32 > 0.91, "{}", all / rows.len() as f32);
}
