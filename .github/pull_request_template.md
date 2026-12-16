## What changes for the user or developer?

<!-- Include the issue or roadmap link, scope, and why this approach. -->

## Review

<!-- Which modules and interfaces change? Who should review them? -->
- [ ] Checked compatibility of affected commands, saved projects and plugin permissions.
- [ ] Checked failure and recovery behaviour, including STOP and loss of connection where applicable.
- [ ] Updated affected English and Vietnamese UI text, documentation and tests.

## Evidence

<!-- Replace each entry with commands, platform and observed results, or an explicit reason for N/A.
Do not paste secrets, pairing codes, customer files or private paths. -->

| Layer | Result and evidence |
| --- | --- |
| Unit checks, lint, build and CI | |
| Browser mock, including narrow layout and themes for UI changes | |
| Rust engine and simulator, including negative cases | |
| Desktop or installer, if applicable | |
| Physical hardware, owner only | Not tested |

## Remaining risk and rollback

<!-- What is unverified? Who owns follow-up? How can the change be reverted safely?
Mention changes to data formats or dependencies and any release implications. -->
