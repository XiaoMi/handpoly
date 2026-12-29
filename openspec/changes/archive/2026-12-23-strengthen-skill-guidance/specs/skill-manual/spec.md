# Spec Delta

## MODIFIED Requirements

### Requirement: The help points an agent at the manual

`hand --help` and `hand -h` SHALL show `Hardware Automation aNd Debugger` and, directly under it and above the `Usage:` section with a blank line on each side, an instruction for AI agents to run `hand --skill` once before other `hand` commands. The trailing `Agent? Run: hand --skill` line SHALL be absent and the human-oriented command summary in `after_help` SHALL stay unchanged. Bare `hand` SHALL keep exiting `2` with this help text on stderr, empty stdout and no `error:` line.

#### Scenario: An agent starts at the help

- **WHEN** `hand --help` or `hand -h` runs
- **THEN** stdout contains `Hardware Automation aNd Debugger` followed by a blank line and then the three-line block ``AI agents: Run `hand --skill` once before other `hand` commands.\nIt is offline and side-effect-free. One read gives this build's full manual\n(workflows, `--json`/error contracts, platform rules) instead of `--help` exploration.`` separated by a blank line from `Usage:` below, and neither `Agent? Run: hand --skill` nor `HAND PC SDK command line` appears

#### Scenario: Bare hand keeps its rejection contract

- **WHEN** `hand` runs with no arguments
- **THEN** it exits `2` with empty stdout and help text on stderr (matching `--help` after executable-name normalization) that carries the AI-agent block above `Usage:`, with no `error:` line

#### Scenario: The --skill option help tells agents to run it first

- **WHEN** `hand --help` runs
- **THEN** the `--skill` entry reads `Print the complete offline agent manual (agents: run this first)`
