# Design — setup-from-plugin-document

## D1 The wrapper is removed, not bypassed

The template file is not kept as an alternative input. `--from` names the product document and
nothing else, so there is one shape a person writes and one shape a binding records. A retired
wrapper passed to `--from` is refused by the plugin loader's own rules - it declares no `model`
or no valid `script` - as `config-invalid` naming that document, with no "this looks like a
wrapper" detection: a second diagnostic vocabulary for a file the tool no longer has would keep
the removed layer alive in the failure surface, and the loader's message already says what the
document is missing. The migration for an existing bench is one command with the plugin path it
already names inside the template.

## D2 What `prepare` decides, and in which order

`prepare(directory, from, alias, hw_id)` keeps its one job: settle every host-side rule and
build the bytes, with no side effect. The order is the one a person can debug:

1. `hw_id` shape - from the command line, so no file is named;
2. an explicit `alias` against the binding rule (non-empty, no ASCII whitespace) - also from the
   command line, so no file is named, and checked before the document is read;
3. `Plugin::load(canonicalize(from))` - the loader owns the document, the script, the channel
   defaults and the download block, so setup validates exactly what a reader will later accept;
4. `plugin_package::build` - the package format rules, which can refuse a document the loader
   accepted;
5. the final alias: `--alias` when given, else `plugin.model()`;
6. the alias-conflict precheck, then the render.

`prepare` still writes nothing: the write belongs to `install`, which a caller reaches only after
the daemon confirmed the bytes. The rendered binding needs no loader pass of its own: it is built
from three values the rules above already accepted - the alias (checked when supplied, or the
loader's own `model`), a hardware ID already in shape, and a canonical path - so a fourth member
added later is the only way it could break a loader rule, and that member's validation belongs
with its definition rather than as a check that cannot fail today.

The default cannot be unusable: `Plugin::load` already requires `model` to be non-empty and
whitespace-free, so it satisfies the alias rule by construction. Checking it again would add a
rule about a value the loader owns, and a distinct message for a fault nothing can produce. An
explicit `--alias` is the only alias a caller supplies, so it is the only one checked here.

Canonicalizing `--from` before loading is what lets the recorded `plugin` mean the same thing
from any working directory. The loader resolves the script and the download image against the
document's own directory, so the recorded path is the only relative thing a binding could
misresolve; storing the resolved path removes it.

## D3 The installed document is three facts

`alias`, `hw_id`, `plugin`, in that order. Each is a fact the binding owns: the name this bench
answers to, the board it names, the product it is. Everything else belongs elsewhere.

`channels` is not copied, because a copy is a snapshot of the product's defaults that stops
being true the moment the product changes: the loader merges the product document's entries
under the binding's own per-channel entries, so the defaults still apply and a bench override
written by `hand channel set` still wins - without a second copy to drift. `model` is not
copied because it is product identity, read from the document. Nothing about the package is
recorded - no path, size or time - because the board's `/product/plugin.pkg` is the package's
record and a binding is not a manifest.

Order is the order a person writing the file would use, and it is stable: the installed document
is built from these three values, not from a reordered input, so it no longer depends on how the
input happened to be arranged.

## D4 The removed surface

`resolve_template` and `ResolvedTemplate` disappear. `prepare` reads the document directly, so
there is no second entry point that could install a binding whose document was validated
differently. `Prepared` keeps exactly what a caller needs - the built package, the rendered
document, the target file, the alias and the hardware ID - and `DeviceSetup` keeps the alias,
the hardware ID and the file.

## D5 Conflicts keep their three cases

The precheck compares the final alias against every sibling that parses and passes the loader's
identity rules. Another `hw_id` claiming the alias is refused as `config-invalid` naming both
files, because an alias is a name a person assigned to a board and setup never resolves a
conflict by guessing. The target's own file - same hardware ID - is the update path and is
replaced. A sibling that does not parse, or whose identity the loader rejects, is skipped: it is
not a binding, so it cannot be the legal owner of an alias, and refusing because of it would
keep a directory a person is already repairing unusable. Only the alias's source changes: it is
now `--alias` or the product's `model` instead of a template member.

## D6 Nothing else moves

The order precheck → publish → confirm → write, the single `device.provision` request with its
`fs.put`/`fs.get`/byte comparison, the lazy daemon start, every fault kind, and the
"confirmed publish is never rolled back" rule stay as they are. `--alias` is the only new
argument, and its fault is `config-invalid` - one of the sixteen kinds - raised before any
daemon request, so no kind is added. The `--json` object keeps `dut`, `hw_id`, `file`, `path`,
`size`; `dut` is the final alias, which is what `device list` and every selector will answer to.

## D7 Evidence

The cases that need a board use the existing stand-in daemon, so no hardware is involved: the
default alias is the document's `model`, an explicit `--alias` overrides it, an empty and a
whitespace-bearing `--alias` each fail as `config-invalid` with no request reaching the stand-in
and no directory created, a broken document fails naming that document, a retired wrapper fails
through the loader, the conflict case names both files, the same-hardware-ID case replaces, and
a broken sibling is skipped. One case reads the installed file's members and their order, and
one proves that a binding without `channels` still sees the product's defaults and that
`hand channel set`'s override still wins. The manager's plugin-loss case installs through the
same `prepare`, so it moves to the plugin document and writes its bench override with `config::set`,
the writer `hand channel set` already uses, which keeps its "the DUT's own entry stays in force"
assertion true. The chain is `cargo fmt --check`, clippy with
`-D warnings`, the workspace suite, rustdoc and `openspec validate --all --strict`, all without
hardware.

## D8 Out of scope

No IPC method, error kind, firmware, `hand-fw`, package format or download-path change. No
deprecation shim for the template shape and no migration command: the retired file simply stops
being an input. No physical board run: the publish path and the board protocol are untouched,
and the stand-in covers the order and the faults.
