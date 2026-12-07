# PR & Commit Hygiene

- Every change to "modootoday/main" lands via a Pull Request from a topic branch matching `agy/<lane>/<slug>` (for example `agy/<core-or-gov>/<topic>`).
- Use Conventional Commits (`feat|fix|refactor|perf|docs|test|build|ci|chore`), header length `<= 72` chars, and include one stable `Arks-Change-Id: chg-<hex>` trailer.
- Use GitHub noreply identity (`Choi Won <1237913+myso-kr@users.noreply.github.com>`). Never include AI `Co-authored-by` trailers or session links.
- Never report any check as passing without directly observing exit code `0` on the final repository state.
