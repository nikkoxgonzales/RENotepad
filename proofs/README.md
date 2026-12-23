# Proofs

[Kani](https://model-checking.github.io/kani/) proofs of rules from
[docs/dev/BUGS.md](../docs/dev/BUGS.md). A property test tries many inputs. A proof covers
all inputs in its limits, and it also shows that the code does not panic there.

**State: written, not run yet.** Until a run passes, this folder proves nothing.

The proofs compile the real source files of the app (`src/lib.rs` names them by path). The
app and its `Cargo.toml` do not know this folder.

## Run

Kani does not run on Windows. From the root of the repository:

```
docker build -t renotepad-proofs proofs
docker run --rm -v "${PWD}:/src:ro" renotepad-proofs
```

One proof: add `cargo kani --harness NAME` to the second line.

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

True for each input in the bound. They say nothing about a longer text.

| Proof | Rule | Bound |
|---|---|---|
| `a_tab_put_in_a_pane_is_there_one_time` | P1 | 4 panes, 6 tabs |
| `a_closed_tab_leaves_living_panes` | P1 | 4 panes, 6 tabs, one step |
| `a_tab_always_moves_to_the_next_stop` | T6 | 6 units, Tab width up to 16 |
| `word_delete_takes_whole_characters_of_one_line` | T1 | 5 units |
| `a_change_gives_the_new_text_and_goes_back` | T3 | two texts of 4 units |
| `line_breaks_of_two_parts_add_up` | T2 | 6 units |
| `an_arrow_is_a_whole_run_in_the_range` | T6 | 6 units |
| `whitespace_marks_lie_side_by_side` | T6 | 5 units, widths and tab stops up to 64 px |
| `format_json_changes_only_white_space` | T7 | 4 units |

A unit is one UTF-16 code unit, with any of its 65,536 values.

The proofs do not cover Windows calls, drawing, files, threads or the regex library.
