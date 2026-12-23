# Proofs

Proofs of rules from [docs/dev/BUGS.md](../docs/dev/BUGS.md). A property test tries some
inputs. A proof covers all inputs in its limits, and it also shows that the code does not
panic there. Most are [Kani](https://model-checking.github.io/kani/) proofs. The others try
each possible state in a normal test.

**Last run: 23 December 2026, for 0.29.0. All pass** (Kani 0.69.0, CBMC 6.11.0). They found
no fault in the app.

The proofs compile the real source files of the app (`src/lib.rs` names them by path). The
app and its `Cargo.toml` do not know this folder, and CI does not run it.

## Run

Kani does not run on Windows. From the root of the repository:

```
docker build -t renotepad-proofs proofs
docker run --rm --cpus=10 --memory=11g -v "${PWD}:/src:ro" renotepad-proofs
```

The run takes about 3 minutes. One Kani proof: add `cargo kani --harness NAME` to the second line.

## Full proofs

True for each input that the app can have.

| Proof | Rule | Limits |
|---|---|---|
| `a_moved_tab_goes_back_to_its_place` | P1 | none |
| `a_move_keeps_each_tab_in_the_strip_and_apart` | P1 | none |
| `a_ratio_is_always_between_its_limits` | P2 | none: also NaN and infinity |
| `two_panes_and_the_splitter_fill_the_width` | P2 | positions and sizes up to 65,535 px |
| `the_parts_of_a_pane_stay_in_it` | P2 | positions and sizes up to 65,535 px |

## Bounded proofs

True for each input in the bound. They say nothing about a longer text. A unit is one UTF-16
code unit, with any of its 65,536 values.

| Proof | Rule | Bound |
|---|---|---|
| `a_tab_always_moves_to_the_next_stop` | T6 | 6 units, Tab width up to 16 |
| `word_delete_takes_whole_characters_of_one_line` | T1 | 5 units |
| `a_change_from_A_to_B_units` (7 proofs) | T3 | texts of 4 and 4, 3, 2 or 0 units |
| `line_breaks_of_two_parts_add_up` | T2 | 6 units |
| `an_arrow_is_a_whole_run_in_the_range` | T6 | 6 units |
| `marks_of_N_units_lie_side_by_side` (3 proofs) | T6 | 1 to 3 units, widths up to 64 px, tab stops up to 16 px |

## Each state tried

In `src/every_state.rs`. Kani needs more than 11 GB of memory for these.

| Test | Rule | Bound |
|---|---|---|
| `a_tab_put_in_a_pane_is_there_one_time` | P1 | 4 panes, 6 tabs: 1,293,544 states |
| `a_closed_tab_leaves_living_panes` | P1 | 4 panes, 6 tabs, one step: 361,460 states |
| `format_json_changes_only_white_space` | T7 | texts of up to 5 units from 34 characters: 46,812,255 texts |

The 34 characters are one of each character that `json.rs` names, and one of each other kind.
That the other characters behave the same comes from reading the code, not from a proof. A
`\uXXXX` escape is longer than 5 units, so only the property tests cover it.

The proofs do not cover Windows calls, drawing, files, threads or the regex library.
