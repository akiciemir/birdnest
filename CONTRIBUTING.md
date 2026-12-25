# Contributing

1. Fork the repository and create a branch from `main`.
2. Make the change. Keep it small and focused.
3. Run the checks before committing:

   ```powershell
   cargo fmt
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```

   With the GNU toolchain, run cargo through the wrapper script instead: `bash build/cargo.sh <arguments>`, for example `bash build/cargo.sh test`.

4. Add a test for new behavior when it can be tested without a real desktop session. Tests that need a real network are marked `ignore` and are run by hand.
5. Keep files focused. Take a second look at any file above 15 KB.
6. Both languages of a text live in `src/i18n/texts.rs`. Add or change them together.
7. Keep `README.md` (English) and `README.tr.md` (Turkish) in step.
8. Use [Conventional Commits](https://www.conventionalcommits.org/) for commit messages, for example `fix: keep the message waiting when the connection drops`.
9. Open a pull request that says what changed and why.

By contributing, you agree that your contribution is licensed under GPL-3.0.
