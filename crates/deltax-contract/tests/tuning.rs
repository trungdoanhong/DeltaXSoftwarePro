//! What counts as tuning a vision job (`fixtures/vision/job-tuning.json`): the browser mock
//! answers the same examples in `src/api/mock/vision.test.ts`.

use deltax_contract::VisionJob;
use serde_json::Value;

#[test]
fn only_tuning_is_tuning() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/vision/job-tuning.json"
    );
    let examples: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let read = |job: &Value| -> VisionJob { serde_json::from_value(job.clone()).unwrap() };
    let before = read(&examples["job"]);
    assert!(before.only_tuned(&before));
    for change in examples["changes"].as_array().unwrap() {
        let at = change["at"].as_str().unwrap();
        let mut next = examples["job"].clone();
        let (parent, key) = at.rsplit_once('/').unwrap();
        next.pointer_mut(parent).unwrap()[key] = change["value"].clone();
        let next = read(&next);
        assert_ne!(before, next, "{at} changes nothing");
        assert_eq!(
            before.only_tuned(&next),
            change["tuned"].as_bool().unwrap(),
            "{at}"
        );
    }
}

/// A number that goes to a window and comes back is the same number: a job sent back
/// unchanged is unchanged, also while a program runs.
#[test]
fn numbers_survive_the_way_to_a_window_and_back() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..20_000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let number = (seed >> 11) as f64 / (1u64 << 53) as f64 * 1000.0 - 500.0;
        let text = serde_json::to_string(&number).unwrap();
        assert_eq!(
            serde_json::from_str::<f64>(&text).unwrap(),
            number,
            "{text}"
        );
    }
}
