#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (remote, output) = text.split_once('\n').unwrap_or(("origin", text));
    let _ = multigit::domain::back::parse_head(output, remote);
});
