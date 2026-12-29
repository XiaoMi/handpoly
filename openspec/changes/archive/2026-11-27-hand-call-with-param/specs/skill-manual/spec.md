# Spec Delta

## ADDED Requirements

### Requirement: The manual explains call arguments and shell quoting

The manual SHALL state that `hand call <FUNCTION> [ARGS]... [--device <DEVICE>] [--json]` accepts positional scalar arguments, describe the scalar inference rules (`true`/`True`, `false`/`False`, `null`/`None`, `0x` hex, JSON numbers without leading zeros, `"..."` JSON string literals, and bareword strings), and show `--` for hyphenated arguments and how to quote explicit string literals across POSIX and Windows shells.

#### Scenario: An agent reads the Call section

- **WHEN** `hand --skill` runs
- **THEN** its Call section documents `hand call <FUNCTION> [ARGS]...`, the scalar inference rules, `--` for flag-like arguments, and the quoting spellings for passing explicit string literals in POSIX shells, PowerShell and `cmd.exe`
