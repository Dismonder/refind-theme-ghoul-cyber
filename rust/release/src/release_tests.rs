//! Unit tests of the flow on a fake host: arguments, names, order, sums, failures.

use super::*;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Sink {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

/// A host on a temp folder: `git archive` writes a small file, builds write 1.5 MB.
struct Fake {
    repo: PathBuf,
    describe: Option<String>,
    porcelain: String,
    failing: Vec<(String, String)>,
    calls: Mutex<Vec<String>>,
}

impl Fake {
    fn new(repo: &Path) -> Self {
        Fake {
            repo: repo.to_path_buf(),
            describe: Some("v9.9-1-gabc\n".to_string()),
            porcelain: String::new(),
            failing: Vec::new(),
            calls: Mutex::new(Vec::new()),
        }
    }
}

impl Host for Fake {
    fn repo(&self) -> &Path {
        &self.repo
    }

    fn skins(&self) -> Vec<String> {
        vec!["alpha".to_string(), "beta".to_string()]
    }

    fn git(&self, args: &[String]) -> std::io::Result<GitRun> {
        self.calls.lock().unwrap().push(args[2..].join(" "));
        match args[2].as_str() {
            "describe" => Ok(GitRun {
                success: self.describe.is_some(),
                stdout: self.describe.clone().unwrap_or_default(),
            }),
            "status" => Ok(GitRun {
                success: true,
                stdout: self.porcelain.clone(),
            }),
            _ => {
                let target = &args[args.iter().position(|a| a == "-o").unwrap() + 1];
                std::fs::write(target, b"source").unwrap();
                Ok(GitRun {
                    success: true,
                    stdout: String::new(),
                })
            }
        }
    }

    fn cpu_count(&self) -> usize {
        8
    }

    fn build_package(
        &self,
        console: &Console,
        theme: &str,
        res: &str,
        version: &str,
        out_dir: &Path,
    ) -> Result<(String, u64), String> {
        console.println(&format!("[1/5] background {theme} {res}"));
        if let Some((_, message)) = self.failing.iter().find(|(t, _)| t == theme) {
            return Err(message.clone());
        }
        let name = package_name(version, theme, res);
        std::fs::write(out_dir.join(&name), vec![b'z'; 1_500_000]).unwrap();
        Ok((name, 1_500_000))
    }
}

fn run_with(host: &Fake, args: &[&str]) -> (i32, String, String) {
    let (out, err) = (Sink::default(), Sink::default());
    let console = Console::new(Box::new(out.clone()), Box::new(err.clone()), false);
    let argv: Vec<String> = args.iter().map(ToString::to_string).collect();
    let code = run(host, &console, &argv);
    (code, out.text(), err.text())
}

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn names_follow_the_original() {
    assert_eq!(
        package_name("v2.0.0", "night-city", "1440p"),
        "ghoul-cyber-v2.0.0-night-city-1440p.zip"
    );
    assert_eq!(
        source_archive_name("v2.0.0"),
        "refind-theme-ghoul-cyber-v2.0.0.zip"
    );
    let text = install_txt("v2.0.0", "night-city", "4k", 3840, 2160);
    assert!(text.starts_with("Ghoul Cyber v2.0.0 - night-city - 4k (3840x2160)\n===="));
    assert!(text.contains("(refind-theme-ghoul-cyber-v2.0.0.zip)"));
    assert!(text.contains("then S:\\EFI\\refind)"));
    assert!(text.contains("Zalecane: użyj instalatora"));
    assert!(text.ends_with("3. Uruchom komputer ponownie.\n"));
    assert!(!text.contains('{'));
    // one pass: a value that looks like a field is not substituted again
    assert!(
        install_txt("{theme}", "t", "r", 1, 2).starts_with("Ghoul Cyber {theme} - t - r (1x2)")
    );
}

#[test]
fn python_helpers() {
    use serde_json::json;
    for falsy in [
        json!(null),
        json!(false),
        json!(0),
        json!(0.0),
        json!(""),
        json!([]),
        json!({}),
    ] {
        assert!(!truthy(&falsy), "{falsy}");
    }
    for truth in [
        json!(true),
        json!(1),
        json!("x"),
        json!([0]),
        json!({"a": 0}),
    ] {
        assert!(truthy(&truth), "{truth}");
    }
    let sep = if cfg!(windows) { '\\' } else { '/' };
    assert_eq!(py_path(Path::new("./a//b/./c")), format!("a{sep}b{sep}c"));
    assert_eq!(py_path(Path::new(".")), ".");
    assert_eq!(py_path(Path::new("")), ".");
    assert_eq!(py_path(Path::new("../x")), format!("..{sep}x"));
    assert_eq!(
        sort_key("A.zip"),
        if cfg!(windows) { "a.zip" } else { "A.zip" }
    );
}

#[test]
fn source_archive_only() {
    let dir = temp();
    let fake = Fake::new(dir.path());
    let out = dir.path().join("rel");
    let (code, stdout, stderr) = run_with(
        &fake,
        &[
            "--version",
            "v1",
            "--out",
            out.to_str().unwrap(),
            "--no-prebuilt",
        ],
    );
    assert_eq!((code, stderr.as_str()), (0, ""));
    let shown = py_path(&out.join("v1"));
    assert_eq!(
        stdout,
        format!(
            "source archive: refind-theme-ghoul-cyber-v1.zip\n1 archives + SHA256SUMS.txt in {shown} (0 MB)\n"
        )
    );
    let sums = std::fs::read_to_string(out.join("v1/SHA256SUMS.txt")).unwrap();
    assert_eq!(
        sums,
        format!(
            "{:x}  refind-theme-ghoul-cyber-v1.zip\n",
            Sha256::digest(b"source")
        )
    );
}

#[test]
fn prebuilt_packages_are_built_theme_by_theme_and_summed_in_name_order() {
    let dir = temp();
    let fake = Fake::new(dir.path());
    let out = dir.path().join("rel");
    // an old file in the folder goes away, the version comes from `git describe`
    std::fs::create_dir_all(out.join("v9.9-1-gabc")).unwrap();
    std::fs::write(out.join("v9.9-1-gabc/old.zip"), b"old").unwrap();
    let (code, stdout, stderr) = run_with(
        &fake,
        &[
            "--out",
            out.to_str().unwrap(),
            "--themes",
            "beta",
            "ghoul-cyber",
            "--resolutions",
            "4k",
            "1080p",
            "--jobs",
            "1",
        ],
    );
    assert_eq!((code, stderr.as_str()), (0, ""));
    // worker lines and report lines come from different threads: compare them apart
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines[0],
        "source archive: refind-theme-ghoul-cyber-v9.9-1-gabc.zip"
    );
    assert_eq!(lines[1], "building 4 ready-made packages with 1 workers...");
    let progress: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| l.starts_with("[1/5]"))
        .collect();
    assert_eq!(
        progress,
        [
            "[1/5] background beta 4k",
            "[1/5] background beta 1080p",
            "[1/5] background ghoul-cyber 4k",
            "[1/5] background ghoul-cyber 1080p"
        ]
    );
    let reports: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| l.starts_with("  ["))
        .collect();
    assert_eq!(
        reports,
        [
            "  [1/4] ghoul-cyber-v9.9-1-gabc-beta-4k.zip  1.5 MB",
            "  [2/4] ghoul-cyber-v9.9-1-gabc-beta-1080p.zip  1.5 MB",
            "  [3/4] ghoul-cyber-v9.9-1-gabc-ghoul-cyber-4k.zip  1.5 MB",
            "  [4/4] ghoul-cyber-v9.9-1-gabc-ghoul-cyber-1080p.zip  1.5 MB"
        ]
    );
    let last = lines.last().unwrap();
    assert!(last.starts_with("5 archives + SHA256SUMS.txt in "));
    assert!(last.ends_with("(6 MB)"), "{last}");
    let sums = std::fs::read_to_string(out.join("v9.9-1-gabc/SHA256SUMS.txt")).unwrap();
    let names: Vec<&str> = sums
        .lines()
        .map(|l| l.split_once("  ").unwrap().1)
        .collect();
    assert_eq!(
        names,
        [
            "ghoul-cyber-v9.9-1-gabc-beta-1080p.zip",
            "ghoul-cyber-v9.9-1-gabc-beta-4k.zip",
            "ghoul-cyber-v9.9-1-gabc-ghoul-cyber-1080p.zip",
            "ghoul-cyber-v9.9-1-gabc-ghoul-cyber-4k.zip",
            "refind-theme-ghoul-cyber-v9.9-1-gabc.zip"
        ]
    );
    assert!(!out.join("v9.9-1-gabc/old.zip").exists());
}

#[test]
fn many_workers_report_in_completion_order_all_the_same() {
    let dir = temp();
    let fake = Fake::new(dir.path());
    let out = dir.path().join("rel");
    let (code, stdout, _) = run_with(
        &fake,
        &[
            "--version",
            "v",
            "--out",
            out.to_str().unwrap(),
            "--themes",
            "alpha",
            "beta",
            "--jobs",
            "3",
        ],
    );
    assert_eq!(code, 0);
    assert!(stdout.contains("building 6 ready-made packages with 3 workers..."));
    let done = stdout.lines().filter(|l| l.starts_with("  [")).count();
    assert_eq!(done, 6);
    assert!(stdout.contains("  [6/6] ghoul-cyber-v-"));
}

#[test]
fn a_failed_package_is_reported_and_the_exit_code_is_one() {
    let dir = temp();
    let mut fake = Fake::new(dir.path());
    fake.failing = vec![(
        "alpha".to_string(),
        "alpha: missing art.png/art.jpg in x".to_string(),
    )];
    let out = dir.path().join("rel");
    let (code, stdout, stderr) = run_with(
        &fake,
        &[
            "--version",
            "v",
            "--out",
            out.to_str().unwrap(),
            "--themes",
            "alpha",
            "beta",
            "--resolutions",
            "4k",
            "--jobs",
            "1",
        ],
    );
    assert_eq!(code, 1);
    assert!(stdout.contains("  [1/2] FAILED alpha 4k: alpha: missing art.png/art.jpg in x\n"));
    assert!(stdout.contains("  [2/2] ghoul-cyber-v-beta-4k.zip  1.5 MB\n"));
    assert!(stdout.contains("2 archives + SHA256SUMS.txt in "));
    assert_eq!(
        stderr,
        "FAILED:\n  alpha 4k: alpha: missing art.png/art.jpg in x\n"
    );
}

#[test]
fn unknown_themes_are_a_usage_error_before_anything_is_written() {
    let dir = temp();
    let fake = Fake::new(dir.path());
    let out = dir.path().join("rel");
    let (code, stdout, stderr) = run_with(
        &fake,
        &[
            "--version",
            "v",
            "--out",
            out.to_str().unwrap(),
            "--themes",
            "zeta",
            "alpha",
            "yy",
            "zeta",
        ],
    );
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(stderr.starts_with("usage: make_release.py [-h]"));
    assert!(stderr.ends_with("make_release.py: error: unknown themes: yy, zeta\n"));
    assert!(!out.exists());
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn git_trouble_and_dirty_trees() {
    let dir = temp();
    let mut fake = Fake::new(dir.path());
    fake.describe = None;
    fake.porcelain = " M x\n".to_string();
    let out = dir.path().join("rel");
    let (code, stdout, _) = run_with(&fake, &["--out", out.to_str().unwrap(), "--no-prebuilt"]);
    assert_eq!(code, 0);
    assert!(stdout.starts_with(
        "warning: uncommitted changes are NOT in the source archive (git archive uses HEAD)\nsource archive: refind-theme-ghoul-cyber-dev.zip\n"
    ));
    assert!(out.join("dev/SHA256SUMS.txt").is_file());
}

#[test]
fn bad_pool_sizes_fail_after_the_banner() {
    let dir = temp();
    let fake = Fake::new(dir.path());
    let out = dir.path().join("rel");
    let (code, stdout, stderr) = run_with(
        &fake,
        &[
            "--version",
            "v",
            "--out",
            out.to_str().unwrap(),
            "--themes",
            "--jobs",
            "0",
        ],
    );
    assert_eq!(code, 1);
    assert!(stdout.ends_with("building 0 ready-made packages with 0 workers...\n"));
    assert_eq!(stderr, "ValueError: max_workers must be greater than 0\n");
}

#[test]
fn empty_lists_build_nothing_and_default_workers_are_cpus_minus_one() {
    let dir = temp();
    let fake = Fake::new(dir.path());
    let out = dir.path().join("rel");
    let (code, stdout, _) = run_with(
        &fake,
        &["--version", "v", "--out", out.to_str().unwrap(), "--themes"],
    );
    assert_eq!(code, 0);
    assert!(stdout.contains("building 0 ready-made packages with 7 workers...\n"));
    // no archive but the source one: still a SHA256SUMS.txt with its line
    let sums = std::fs::read_to_string(out.join("v/SHA256SUMS.txt")).unwrap();
    assert_eq!(sums.lines().count(), 1);
}

#[test]
fn usage_errors_and_help_are_the_parsers() {
    let dir = temp();
    let fake = Fake::new(dir.path());
    let (code, stdout, stderr) = run_with(&fake, &["--help"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert!(stdout.starts_with("usage: make_release.py [-h] [--version VERSION] [--out OUT]\n"));
    assert!(stdout.contains("Ready-made packages are built for nobody's PC in particular"));
    let (code, _, stderr) = run_with(&fake, &["--resolutions", "8k"]);
    assert_eq!(code, 2);
    assert!(stderr.ends_with(
        "make_release.py: error: argument --resolutions: invalid choice: '8k' (choose from 4k, 1440p, 1080p)\n"
    ));
}
