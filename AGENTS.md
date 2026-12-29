# Project Instructions

## Purpose
Build a Rust push-to-talk voice application.
The project owner is learning agentic software development.
Agents implement features, review code, and provide evidence.

## Engineering Rules
- Read DESIGN.md and TASKS.md before starting.
- Implement only the current milestone.
- Keep changes small and focused.
- Prefer simple Rust code.
- Explain significant architectural decisions.
- Avoid unnecessary dependencies.
- Never commit secrets or credentials.
- Do not change requirements without owner approval.

## Verification
Run these commands when applicable:

cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

Report actual results and any failures.

## Agent Roles

### Implementation Agent
- Implement the assigned milestone.
- Add meaningful automated tests.
- Update documentation.
- Summarize changes and limitations.

### Review Agent
- Independently review the implementation.
- Look for correctness, concurrency, security,
  and testing problems.
- Report findings with file locations and evidence.
- Do not modify implementation code during review.

## Handoffs
- Record reviews in reviews/.
- Include severity, evidence, and suggested fixes.
- The implementation agent evaluates each finding.
- The project owner approves the final changes.