#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let mut parts = text.splitn(3, '\0');
    let refs = parts.next().unwrap_or("");
    let remotes = parts.next().unwrap_or("");
    let current = parts.next();
    let merged = std::collections::HashSet::new();
    let read = multigit::domain::branches::Read {
        refs,
        remotes,
        merged: &merged,
        current,
    };
    let _ = multigit::domain::branches::parse_branch_refs(&read);
});
