//! The comment sample generator (`examples/comment-samples`) run in-process, so it cannot rot:
//! every scenario but the 2,000-thread one makes its document through the engine's commands,
//! holds the threads and comments it should, saves a `.docx`, and the file opens again with the
//! same threads; a saved sample round-tripped (opened, one reply added, saved) does too.

#[path = "../examples/comment-samples/matrix.rs"]
mod matrix;

#[test]
fn every_comment_sample_reopens_with_its_threads() {
    let mut failed = Vec::new();
    let mut saved = None;
    for scenario in matrix::SCENARIOS.iter().filter(|s| s.name != "threads-2000") {
        let name = format!("{}.docx", scenario.name);
        match matrix::sample(scenario).and_then(|(bytes, before)| matrix::reopens(&name, &bytes, &before).map(|()| bytes)) {
            Ok(bytes) if scenario.name == "reply-chain" => saved = Some(bytes),
            Ok(_) => {}
            Err(error) => failed.push(error),
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));

    let bytes = saved.unwrap_or_else(|| panic!("no reply-chain sample"));
    let (again, before) = matrix::round_trip("reply-chain.docx", &bytes).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(before.len(), 1);
    assert_eq!(before[0]["comments"].as_array().map(Vec::len), Some(5), "one reply added to the four comments");
    matrix::reopens("reply-chain.docx", &again, &before).unwrap_or_else(|error| panic!("{error}"));
}
