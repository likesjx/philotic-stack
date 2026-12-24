//! The operator's tool for the Beacon record grants. The rules it follows are
//! in [`ig_runner::tandem::grants`].
//!
//! ```text
//! # Once, as the publisher (root) and as the runner's own user:
//! ig-grants start --file /etc/.../grants.json.record --after 0
//! ig-grants start --file /var/lib/.../grants.state --after 0
//! # For every change, as the publisher:
//! ig-grants publish --binding controller.json --next next.json --set grants.json
//! ```
//!
//! `publish` prints the generation and digest it put in force. Note them off
//! this machine: after a restore, `--after` needs that generation.

use anyhow::{Context, Result, bail};
use datasource::protected_file::my_uid;
use ig_runner::tandem::{ControllerBinding, grants};
use std::path::PathBuf;

const USAGE: &str = "usage: ig-grants start --file FILE --after GENERATION\n       \
     ig-grants publish --binding FILE --next FILE --set FILE";

/// The values of exactly these options, in this order.
fn options<const N: usize>(names: [&str; N], given: &[String]) -> Result<[String; N]> {
    let mut found = names.map(|_| None);
    for pair in given.chunks(2) {
        let slot = names.iter().position(|name| *name == pair[0]);
        match (slot.map(|index| &mut found[index]), pair.get(1)) {
            (Some(slot @ None), Some(value)) => *slot = Some(value.clone()),
            _ => bail!(USAGE),
        }
    }
    if found.iter().any(Option::is_none) {
        bail!(USAGE);
    }
    Ok(found.map(Option::unwrap_or_default))
}

fn run(args: &[String]) -> Result<String> {
    match args.split_first() {
        Some((command, rest)) if command == "start" => {
            let [file, after] = options(["--file", "--after"], rest)?;
            let after = after.parse().context("--after must be a generation")?;
            grants::start(&PathBuf::from(file), after)?;
            Ok(format!("ready for generations above {after}"))
        }
        Some((command, rest)) if command == "publish" => {
            let [binding, next, set] =
                options(["--binding", "--next", "--set"], rest)?.map(PathBuf::from);
            let store = ControllerBinding::load(&binding, my_uid())?.store;
            let done = grants::publish(&next, &set, &store)?;
            Ok(format!("generation {} {}", done.generation, done.digest))
        }
        _ => bail!(USAGE),
    }
}

fn main() -> Result<()> {
    println!("{}", run(&std::env::args().skip(1).collect::<Vec<_>>())?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_exact() {
        let given = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let two = |text: &str| options(["--a", "--b"], &given(text));
        assert_eq!(two("--b 2 --a 1").unwrap(), ["1", "2"]);
        for bad in [
            "--a 1",
            "--a 1 --b",
            "--a 1 --a 2",
            "--a 1 --b 2 --b 3",
            "--a 1 --b 2 --c 3",
        ] {
            assert!(two(bad).is_err(), "{bad}");
        }
        for bad in ["", "other", "start --file /x --after -1"] {
            assert!(run(&given(bad)).is_err(), "{bad}");
        }
    }
}
