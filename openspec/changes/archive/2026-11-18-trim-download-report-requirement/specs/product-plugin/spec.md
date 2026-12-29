## MODIFIED Requirements

### Requirement: A download reports eleven fixed members

`--json` SHALL print one object whose members, in order, are: strings `dut` and `hw_id`;
`target` as the selected name or `null`; strings `channel`, `port` and `image`; hooks
`pre_download` and `post_download` (`string` or `null`); integer `exit_code`; then `stdout`
and `stderr`, decoded lossily as UTF-8. The default SHALL print those facts as `name: value`
lines, `-` for a skipped hook or unnamed target, without the captured bodies. Nothing SHALL
print before the last step succeeds.

#### Scenario: Both modes report the same facts

- **WHEN** one run succeeds and is repeated with `--json`
- **THEN** the text lines and the object name the same DUT, hardware ID, target,
  channel, port, image, hooks and `exit_code`

#### Scenario: A skipped hook is absent in both modes

- **WHEN** neither hook is resolved
- **THEN** the object carries `null` and the text carries `-` for both
#### Scenario: A named target reaches the report

- **WHEN** `--target app` selects the target named `app`
- **THEN** the object carries `"target": "app"` third and the text carries
  `target: app`

#### Scenario: An unnamed download reports no target

- **WHEN** the document declares one unnamed download and the run succeeds
- **THEN** the object carries `"target": null` and the text carries `target: -`

#### Scenario: A failure prints no partial object

- **WHEN** any step fails after the image was settled
- **THEN** stdout stays empty
