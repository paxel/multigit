#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (current, names) = text.split_once('\n').unwrap_or(("", text));
    let _ = multigit::domain::details::parse_branches(names, Some(current));
});
