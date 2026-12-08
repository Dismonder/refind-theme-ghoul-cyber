//! `Random` against values dumped from CPython (`tools/dump_random.py`).

use render::pyrandom::Random;
use serde_json::Value;

fn data() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/random.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn ints(v: &Value) -> Vec<i64> {
    v.as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect()
}

#[test]
fn matches_cpython() {
    let data = data();
    for (key, entry) in data.as_object().unwrap() {
        let Ok(seed) = key.parse::<u128>() else { continue };
        let mut r = Random::new(seed);
        for want in entry["random"].as_array().unwrap() {
            assert_eq!(r.random(), want.as_f64().unwrap(), "random() seed {seed}");
        }
        let mut r = Random::new(seed);
        let got: Vec<i64> = (0..40).map(|_| i64::from(r.randrange(15))).collect();
        assert_eq!(got, ints(&entry["randrange15"]), "randrange(15) seed {seed}");
        let mut r = Random::new(seed);
        let got: Vec<i64> = (0..40).map(|_| r.randrange_from(165, 240)).collect();
        assert_eq!(got, ints(&entry["randrange165_240"]), "randrange(165, 240) seed {seed}");
        let mut r = Random::new(seed);
        let mut got: Vec<i64> = (0..40).map(|_| r.randint(0, 1079)).collect();
        got.extend((0..20).map(|_| r.randint(40, 250)));
        assert_eq!(got, ints(&entry["randint"]), "randint seed {seed}");
        let mut r = Random::new(seed);
        let got: Vec<i64> = (0..40).map(|_| r.choice(&[20, 25, 30, 35, 40])).collect();
        assert_eq!(got, ints(&entry["choice"]), "choice seed {seed}");
        let mut r = Random::new(seed);
        let mut got: Vec<i64> = (0..10).map(|_| i64::from(r.randrange(2u32.pow(31) + 11))).collect();
        got.extend((0..3).map(|_| i64::from(r.randrange(1))));
        assert_eq!(got, ints(&entry["randrange_big"]), "randrange(big) seed {seed}");
    }
    // `random.seed(42)` on the module-level generator is `Random(42)`
    let mut r = Random::new(42);
    let got: Vec<i64> = (0..10).map(|_| r.randint(0, 1079)).collect();
    assert_eq!(got, ints(&data["global42"]));
}
