//! Open browsers keep their history, cookies and session files locked, so cleaning them while
//! they run silently skips most of it. Before cleaning, Flash Cleaner checks which of the ticked
//! items belong to a running browser and offers to close it first (a normal close, like clicking
//! the X, so tabs come back next time).
use crate::rules::Rule;

/// Custom Clean group → the browser's program name (without .exe).
const BROWSERS: [(&str, &str, &str); 8] = [
    ("Microsoft Edge", "msedge", "Microsoft Edge"),
    ("Google Chrome", "chrome", "Google Chrome"),
    ("Brave", "brave", "Brave"),
    ("Vivaldi", "vivaldi", "Vivaldi"),
    ("Opera", "opera", "Opera"),
    ("Firefox", "firefox", "Firefox"),
    ("Thunderbird", "thunderbird", "Thunderbird"),
    ("Internet Explorer", "iexplore", "Internet Explorer"),
];

/// A running program whose files are about to be cleaned.
#[derive(Clone, Debug)]
pub struct Running {
    pub name: String,
    pub exe: String,
}

/// Running browsers that own any of the chosen rules.
pub fn running_for(rules: &[Rule], chosen: &[usize]) -> Vec<Running> {
    let mut wanted: Vec<(&str, &str)> = Vec::new();
    for i in chosen {
        let Some(r) = rules.get(*i) else { continue };
        if let Some((_, exe, name)) = BROWSERS.iter().find(|(g, _, _)| r.group == *g) {
            if !wanted.iter().any(|(e, _)| e == exe) {
                wanted.push((exe, name));
            }
        }
    }
    if wanted.is_empty() {
        return vec![];
    }
    let procs = crate::system::running_processes();
    wanted.into_iter().filter(|(exe, _)| procs.iter().any(|p| p == exe)).map(|(exe, name)| Running { name: name.to_string(), exe: exe.to_string() }).collect()
}

/// Close the browsers the normal way (like clicking X) and wait up to 15 seconds for them to
/// exit. Returns the names that are still open.
pub fn close(list: &[Running]) -> Vec<String> {
    for b in list {
        let _ = crate::system::run_hidden("taskkill", &["/IM", &format!("{}.exe", b.exe)]);
    }
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let procs = crate::system::running_processes();
        if !list.iter().any(|b| procs.iter().any(|p| *p == b.exe)) {
            return vec![];
        }
    }
    let procs = crate::system::running_processes();
    list.iter().filter(|b| procs.iter().any(|p| *p == b.exe)).map(|b| b.name.clone()).collect()
}
