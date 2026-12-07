# Specfold Discipline

- Run `specfold context <path>` and `specfold show <id>` before modifying governed code or specifications.
- Follow spec-first commit order: update or author the governing SoT/ADR/Plan before or alongside implementation, keeping `rel.governs` strictly scoped to existing paths.
- Every active SoT MUST declare `owners` and a concrete `verify` command; every active ADR MUST declare `decision_makers`.
- Run `specfold check` after every spec or governed code change and confirm `0 error(s), 0 warning(s)` before completing work.
