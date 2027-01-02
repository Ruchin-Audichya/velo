/// Tell the window which commit it was built from.
///
/// Three answers, in order, and the last of them is silence rather than a
/// guess: a source archive has no `.git` and no build environment, and a
/// window saying `unknown` there would be a worse line than no line at all —
/// `render_versions` draws nothing when this is unset.
///
///   1. `VELO_REV`, which is how a release build says it. CI has the
///      revision in the environment and often builds from an export rather
///      than a repository, so asking git there would answer nothing.
///   2. `git rev-parse`, which is every ordinary build from a checkout.
///   3. Nothing.
///
/// Truncated to seven, matching what git itself abbreviates to and what a
/// release title carries — and long enough that GitHub resolves it, which is
/// what makes the link work.
fn revision() {
    println!("cargo:rerun-if-env-changed=VELO_REV");

    let from_env = std::env::var("VELO_REV")
        .ok()
        .filter(|rev| !rev.trim().is_empty());
    let Some(rev) = from_env.or_else(git_revision) else {
        return;
    };
    let short: String = rev
        .trim()
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(7)
        .collect();
    if !short.is_empty() {
        println!("cargo:rustc-env=VELO_REV={short}");
    }
}

/// The checkout's own answer, and what to watch so it stays current.
///
/// Without a `rerun-if-changed` the revision is baked in at the first build
/// and every later one reports the commit that happened to be checked out
/// that day. What to watch is four files rather than one, because there is
/// no single file a commit is guaranteed to touch:
///
///   `HEAD`             changes when the checkout does.
///   the ref it names   changes when a commit lands on this branch — but
///                      only exists while the ref is loose.
///   `packed-refs`      is where that ref goes after a `git gc`, and where
///                      it moves back out of.
///   `logs/HEAD`        is appended on every commit and every checkout, and
///                      is the one that covers the gap: with the branch
///                      packed, a commit writes a *new* loose ref that no
///                      earlier build could have named, and neither `HEAD`
///                      nor `packed-refs` moves.
///
/// Only the ones that are there. Cargo reads a missing `rerun-if-changed`
/// path as changed, so naming a file that does not exist yet — the loose ref
/// of a packed branch, a reflog somebody turned off — would recompile this
/// crate on every build for the rest of the checkout's life. Which leaves
/// one gap by construction: a repository with no reflog *and* a packed
/// branch can report the previous commit until some other input moves. That
/// is a stale line in a footer, and the alternative is a permanent rebuild
/// of the largest crate here.
///
/// `git rev-parse --git-path` rather than joining paths onto `.git`, because
/// a worktree's `.git` is a file and its HEAD is somewhere else entirely.
fn git_revision() -> Option<String> {
    let dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR")?);

    let mut watch = vec![
        "HEAD".to_owned(),
        "packed-refs".to_owned(),
        "logs/HEAD".to_owned(),
    ];
    watch.extend(git(&dir, &["symbolic-ref", "--quiet", "HEAD"]));
    for path in watch {
        if let Some(resolved) = git(&dir, &["rev-parse", "--git-path", &path]) {
            let resolved = dir.join(resolved);
            if resolved.exists() {
                println!("cargo:rerun-if-changed={}", resolved.display());
            }
        }
    }

    git(&dir, &["rev-parse", "--short=7", "HEAD"])
}

/// Run git in the crate's directory, or answer `None`.
///
/// Every way this fails means the same thing — no revision to report — so
/// they are one arm: git absent, this not being a repository, a repository
/// git refuses to read.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim().to_owned();
    (!text.is_empty()).then_some(text)
}
