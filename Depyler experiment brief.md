# Depyler experiment brief

Dec 17, 2026 · @John

## Where we’re starting

Depyler is an existing open-source Python-to-Rust transpiler (MIT license), and a copy is already cloned on this machine. It is about 11 months old, with 422 GitHub stars and 27 forks. John, who is running this, knows Python but no Rust, so everything below should be explained in plain English.

Depyler works from fixed rules, not from an AI model. Its pipeline is Python AST → intermediate representation → type inference → Rust AST → generated Rust code. It has a verify mode that checks the Rust behaves like the Python, and it tries to infer ownership and borrowing on its own.

What it covers, per its README:

- It translates annotated Python, so it wants type hints.
- It supports 27 standard-library modules. NumPy, pandas and requests are not on its list.
- It does not support eval/exec, runtime reflection, multiple inheritance or monkey patching.
- When Rust fails to compile, nothing feeds the compiler errors back to fix them.

Its own published compile rates, which have not been checked independently:

| Corpus | Compile rate |
| --- | --- |
| Standard-library scripts | 92.7% (38 of 41) |
| Typed command-line tools | 62.5% (10 of 16) |
| Algorithm-style code | 47.5% (48 of 101) |
| Its own internal examples | 80% (256 of 320) |

## The goal

The long-term idea is a Claude skill that converts a Python project to Rust, using Depyler for the first pass instead of building a transpiler from scratch. The skill would add what Depyler lacks:

1. Guess types for Python code that has no type hints, and have John confirm the guesses.
2. Record what the Python program actually outputs before any Rust exists, as the test baseline.
3. Run `cargo build` with JSON error output, feed the errors back, and repeat until it compiles, stopping after a fixed number of tries.
4. Run the Rust against the recorded baseline and compare outputs.

John may also fix open Depyler issues and reuse parts or methods from it. MIT allows this as long as the copyright notice and license text stay with any code that is lifted.

This session does not build any of that. It only answers whether Depyler is solid enough to build on.

## The experiment

The question is whether Depyler converts a real Python script to working Rust. John has no existing programs to convert, so the test programs have to be written from scratch.

1. Check that Rust’s `cargo` is installed and can fetch crates from this machine, since everything after this depends on it.
2. Build Depyler from the local clone and confirm it runs. Do not use GitHub for this.
3. Propose two small programs and wait for John’s approval before writing them. Each should be about 50 lines, a command-line tool using only the standard library. Write the same program twice: version A with full type hints, version B with none. That way any difference in results comes from the hints and nothing else.
4. Give each program a handful of test inputs, run the Python, and save the exact outputs as the baseline.
5. Run `depyler transpile` on A and B. Try `--verify` on both.
6. Run `cargo build` on each result.
7. Run any Rust that compiled on the same inputs and compare its output to the baseline.
8. Write a short plain-English map of Depyler’s main parts: what each does and roughly how big it is. John will use it later to decide which pieces are worth reusing.

## Ground rules

Get John’s approval before generating any code, and before any GitHub activity such as pushing, pulling, searching or committing. Work only inside the local clone.

- **Change as little as possible.** Do not edit Depyler’s source during this experiment. Keep helper files to the minimum the test needs, and add no new abstractions.
- **Time box.** The whole experiment is two hours. If it is not finished by then, stop and report what was learned so far.
- **Cap the retries.** If a build keeps failing, stop after a few attempts and report the errors instead of looping.
- **Plain English.** John cannot read Rust, so explain errors and results without assuming he can.

## What to report back

For each of the two programs, answer three questions: did Depyler transpile it, did the Rust compile, and did the Rust’s output match the Python baseline. Where something failed, give the error message and what it means in plain English.

Then give a verdict on one question: is Depyler solid enough to build the skill on top of, or does it break on ordinary code? Include how the typed version A compared with the untyped version B, since that gap is where the skill could add the most.
