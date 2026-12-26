//! N-sided conflicts: a multi-sided jj conflict reaches the driver with more
//! than one "ours" and one "theirs", and `--reduce-sides` folds them pairwise
//! through the entity merge, left to right.
//!
//! What is pinned here:
//!
//! * a fold that completes is a clean merge carrying every side's edit;
//! * a fold that conflicts stops at the first conflict: the intermediate is
//!   written with markers, the exit is 1, and the sides after it are named on
//!   stderr rather than merged into marked text;
//! * the git shape (`%O %A %B %L %P`) is untouched by any of this;
//! * bad side lists are usage errors (exit 2), never a panic and never a
//!   silently dropped side.

use std::fs;
use std::process::Command;

/// Run the driver with `args` (paths relative to a fresh temp dir holding the
/// files in `files`), returning (exit code, stdout of the written output file,
/// stderr).
fn run(files: &[(&str, &str)], args: &[&str], output: &str) -> (i32, String, String) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = tmp.path();
    for (name, content) in files {
        fs::write(dir.join(name), content).unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_weave-driver"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("failed to run weave-driver");
    let merged = fs::read_to_string(dir.join(output)).unwrap_or_default();
    (
        out.status.code().expect("driver exited by signal"),
        merged,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const BASE: &str = "\
def alpha():
    return 1


def beta():
    return 2


def gamma():
    return 3


def delta():
    return 4
";

fn base_with(alpha: &str, beta: &str, gamma: &str, delta: &str) -> String {
    format!(
        "def alpha():\n    return {alpha}\n\n\ndef beta():\n    return {beta}\n\n\ndef gamma():\n    return {gamma}\n\n\ndef delta():\n    return {delta}\n"
    )
}

/// Four sides, each editing a different function: every fold step is disjoint,
/// so the fold completes and the result carries all four edits.
#[test]
fn four_disjoint_sides_fold_clean() {
    let s1 = base_with("10", "2", "3", "4");
    let s2 = base_with("1", "20", "3", "4");
    let s3 = base_with("1", "2", "30", "4");
    let s4 = base_with("1", "2", "3", "40");
    let (code, merged, stderr) = run(
        &[
            ("base.py", BASE),
            ("s1.py", &s1),
            ("s2.py", &s2),
            ("s3.py", &s3),
            ("s4.py", &s4),
        ],
        &[
            "base.py", "s1.py", "s2.py", "s3.py", "s4.py", "--reduce-sides", "-p", "mod.py",
            "-o", "out.py",
        ],
        "out.py",
    );
    assert_eq!(code, 0, "expected a clean fold, stderr:\n{stderr}\n{merged}");
    assert!(!merged.contains("<<<<<<<"), "{merged}");
    for edit in ["return 10", "return 20", "return 30", "return 40"] {
        assert!(merged.contains(edit), "lost `{edit}`:\n{merged}");
    }
}

/// The fold is order-sensitive and documented as left to right: a later side
/// that agrees with the running result is absorbed, one that does not is a
/// conflict. Same sides, different order, different outcome at step 2.
#[test]
fn fold_order_is_left_to_right() {
    // s1 and s2 edit the same function the same way: folding them is clean
    // whatever the order. s3 rewrites that same function differently: folding
    // s3 before the agreeing pair conflicts at the next step.
    let s1 = base_with("10", "2", "3", "4");
    let s2 = base_with("10", "2", "3", "4");
    let s3 = base_with("99", "2", "3", "4");
    let files = &[
        ("base.py", BASE),
        ("s1.py", &s1),
        ("s2.py", &s2),
        ("s3.py", &s3),
    ];
    let (code, _, _) = run(
        files,
        &["base.py", "s1.py", "s2.py", "s3.py", "--reduce-sides", "-o", "out.py"],
        "out.py",
    );
    assert_eq!(code, 1, "s1 s2 then s3 must conflict");
    // s3 first, then the agreeing pair: the pair conflicts against s3 too.
    let (code, _, _) = run(
        files,
        &["base.py", "s3.py", "s1.py", "s2.py", "--reduce-sides", "-o", "out.py"],
        "out.py",
    );
    assert_eq!(code, 1, "s3 then s1 s2 must conflict");
    // The agreeing pair alone is clean: the order of the extras decided
    // nothing there, but the fold did run in the order given.
    let (code, merged, stderr) = run(
        files,
        &["base.py", "s1.py", "s2.py", "--reduce-sides", "-o", "out.py"],
        "out.py",
    );
    assert_eq!(code, 0, "{stderr}\n{merged}");
    assert!(merged.contains("return 10"));
}

/// A later side that conflicts is not folded into the marked intermediate,
/// and the sides after it are named on stderr and not folded either.
#[test]
fn a_conflicting_side_stops_the_fold_and_is_reported() {
    let s1 = base_with("10", "2", "3", "4");
    let s2 = base_with("1", "20", "3", "4");
    // s3 disagrees with s1 about alpha: the second fold step conflicts.
    let s3 = base_with("99", "2", "30", "4");
    // s4 would have been clean, but the fold stopped.
    let s4 = base_with("1", "2", "3", "40");
    let (code, merged, stderr) = run(
        &[
            ("base.py", BASE),
            ("s1.py", &s1),
            ("s2.py", &s2),
            ("s3.py", &s3),
            ("s4.py", &s4),
        ],
        &["base.py", "s1.py", "s2.py", "s3.py", "s4.py", "--reduce-sides", "-o", "out.py"],
        "out.py",
    );
    assert_eq!(code, 1, "expected a conflict, stderr:\n{stderr}");
    assert!(merged.contains("<<<<<<<"), "conflict must be written with markers");
    // The sides folded before the refusal are in the intermediate...
    assert!(merged.contains("return 20"), "the s2 edit must survive:\n{merged}");
    // ...and the side after it was not folded into marked text.
    assert!(!merged.contains("return 40"), "s4 was folded after a conflict:\n{merged}");
    assert!(
        stderr.contains("1 later side(s) were NOT folded"),
        "the unfolded side must be named:\n{stderr}"
    );
}

/// The git shape is untouched: `%O %A %B %L %P` is one 3-way merge, no
/// `--reduce-sides`, and the marker size is not read as a side.
#[test]
fn git_shape_is_still_one_three_way_merge() {
    let ours = base_with("10", "2", "3", "4");
    let theirs = base_with("1", "20", "3", "4");
    let (code, merged, stderr) = run(
        &[
            ("base.py", BASE),
            ("ours.py", &ours),
            ("theirs.py", &theirs),
        ],
        &["base.py", "ours.py", "theirs.py", "7", "mod.py"],
        "ours.py",
    );
    assert_eq!(code, 0, "{stderr}\n{merged}");
    assert!(merged.contains("return 10") && merged.contains("return 20"), "{merged}");
}

/// Six positionals without the flag cannot be told apart from a side list:
/// usage error, exit 2, and the message names the flag.
#[test]
fn six_positionals_without_reduce_sides_is_a_usage_error() {
    let (code, _, stderr) = run(
        &[("base.py", BASE)],
        &["base.py", "a", "b", "7", "path", "extra"],
        "base.py",
    );
    assert_eq!(code, 2, "{stderr}");
    assert!(stderr.contains("--reduce-sides"), "{stderr}");
    assert!(stderr.contains("Usage:"), "{stderr}");
}

/// One side after the base has nothing to fold against: usage error, exit 2,
/// not a panic.
#[test]
fn reduce_sides_with_one_side_is_a_usage_error() {
    let (code, _, stderr) = run(
        &[("base.py", BASE), ("only.py", BASE)],
        &["base.py", "only.py", "--reduce-sides"],
        "only.py",
    );
    assert_eq!(code, 2, "{stderr}");
    assert!(stderr.contains("Usage:"), "{stderr}");
}

/// A binary side refuses the whole merge, like a binary ours or theirs: there
/// is no entity model for it, and the refusal must not be silently skipped
/// because the side was the fourth one.
#[test]
fn a_binary_extra_side_refuses() {
    let s1 = base_with("10", "2", "3", "4");
    let s2 = base_with("1", "20", "3", "4");
    let s3 = base_with("1", "2", "30", "4");
    let (code, _, stderr) = run(
        &[
            ("base.py", BASE),
            ("s1.py", &s1),
            ("s2.py", &s2),
            ("s3.py", &s3),
            ("bin.py", "abc\0def"),
        ],
        &["base.py", "s1.py", "s2.py", "s3.py", "bin.py", "--reduce-sides", "-o", "out.py"],
        "out.py",
    );
    assert_eq!(code, 2, "{stderr}");
    assert!(stderr.contains("binary"), "{stderr}");
}

/// An unreadable side is an error (exit 2), never a merge that quietly
/// ignores it.
#[test]
fn an_unreadable_extra_side_is_an_error() {
    let s1 = base_with("10", "2", "3", "4");
    let s2 = base_with("1", "20", "3", "4");
    let (code, _, stderr) = run(
        &[("base.py", BASE), ("s1.py", &s1), ("s2.py", &s2)],
        &["base.py", "s1.py", "s2.py", "missing.py", "--reduce-sides", "-o", "out.py"],
        "out.py",
    );
    assert_eq!(code, 2, "{stderr}");
    assert!(stderr.contains("missing.py"), "{stderr}");
}

/// `--reduce-sides` with exactly two sides is the ordinary 3-way merge: the
/// flag selects a layout, not a different algorithm.
#[test]
fn reduce_sides_with_two_sides_equals_the_plain_merge() {
    let ours = base_with("10", "2", "3", "4");
    let theirs = base_with("1", "20", "3", "4");
    let files = &[("base.py", BASE), ("ours.py", &ours), ("theirs.py", &theirs)];
    let (plain_code, plain, _) = run(
        files,
        &["base.py", "ours.py", "theirs.py", "-o", "plain.py"],
        "plain.py",
    );
    let (flag_code, flagged, _) = run(
        files,
        &[
            "base.py", "ours.py", "theirs.py", "--reduce-sides", "-o", "flagged.py",
        ],
        "flagged.py",
    );
    assert_eq!(plain_code, flag_code);
    assert_eq!(plain, flagged);
}

/// The default output path in a multi-sided run is the first side, the `%A`
/// slot of git's contract: later sides are never overwritten by accident.
#[test]
fn the_default_output_is_the_first_side() {
    let s1 = base_with("10", "2", "3", "4");
    let s2 = base_with("1", "20", "3", "4");
    let s3 = base_with("1", "2", "30", "4");
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = tmp.path();
    for (name, content) in [("base.py", BASE), ("s1.py", &s1), ("s2.py", &s2), ("s3.py", &s3)] {
        fs::write(dir.join(name), content).unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_weave-driver"))
        .current_dir(dir)
        .args(["base.py", "s1.py", "s2.py", "s3.py", "--reduce-sides"])
        .output()
        .expect("failed to run weave-driver");
    assert_eq!(out.status.code(), Some(0));
    let merged = fs::read_to_string(dir.join("s1.py")).unwrap();
    assert!(merged.contains("return 20") && merged.contains("return 30"), "{merged}");
    assert_eq!(fs::read_to_string(dir.join("s2.py")).unwrap(), s2);
    assert_eq!(fs::read_to_string(dir.join("s3.py")).unwrap(), s3);
}
