# Performance

Benchmarks recorded in the repository for the backend, node-memory and the viewer.

Every number below comes from a benchmark recorded in the repository; none was rerun for this
page. They are single runs on one machine, so read them as orders of magnitude, not guarantees.

**Backend, large project.** The [Task24 harness](TASK24-REPORT.md) copies a real
6,711-node project 1× and 30× (30× = 201,330 authored / 599,400 expanded nodes, 570 pages) and
times MCP reads and a one-text-node commit. It ran on an Apple M5 (10 cores, 24 GiB) with a
release build. PostgreSQL 16 ran in a container limited to 2 CPUs / 2 GiB. Values are
**median / p95 ms**. "Before" is the original baseline; "now" is the rerun after the incremental
validation and page-scoped reads of [Task25](TASK25-REPORT.md#task24-rerun-after-slice-4--2026-11-13).

| Operation | Project | SQLite before → now | PostgreSQL before → now |
| --- | --- | --- | --- |
| `get_design_context`, one frame | 1× (6.7k nodes) | 788.8 / 876.2 → **11.3 / 11.5** | 765 / 787.2 → **3.8 / 4.0** |
| `get_design_context`, one frame | 30× (201k nodes) | 42,608.6 / 46,357.8 → **212.4 / 216.4** | 30,426.1 / 34,675.8 → **403.1 / 410.2** |
| `get_outline`, one page | 30× | 1,824 / 2,529.8 → **249.2 / 268.3** | 1,233 / 1,280.8 → **417.8 / 467.8** |
| Commit, strict (`apply_batch`) | 1× | 404.8 / 422 → **63.5 / 65.7** | 377.2 / 389.8 → **98.2 / 129** |
| Commit, strict | 30× | 12,723.7 / 13,348.2 → **2,030.6 / 3,547.4** | 12,639 / 13,294.1 → **2,444.4 / 2,789.7** |
| Commit, page-scoped (`pageIds`) | 30× | 38,871.9 / 40,419.7 → **1,880.9 / 3,403** | 34,121.9 / 55,458.4 → **2,269.4 / 2,646.1** |
| Storage cold snapshot load | 30× | 225.5 / 256.8 | 356.2 / 421.9 |

The 30× responses stay the same size as at 1× (outline 72 KB, context 92 KB): the work grows
with the project, but the answer does not. Write latency at 30× is still above the ~1.5 s target
recorded in the report; validation dominates it.

**Node-memory (always on).** [Task28](../tasks/28-node-memory-integration.md) introduced it and
[Task41](../tasks/41-node-memory-engine.md) phase 1 made it the only path: hot projects stay in RAM
(`crates/node-memory`, struct `NodeMemory`) with indexes updated per operation, every latest-revision
read and every batch goes through it, and the database stays the source of truth. Since phase 4 there is no
storage snapshot cache: full snapshots of the latest revision are copies of the resident project. There are no
flags or modes any more; the "Flag off" and "Flag on" columns below are the Task28 measurements of
the former database-only path and the opt-in memory path. The figures below were measured on a
generated 200k-node fixture with PostgreSQL and a release build; the source does not record the
hardware. This fixture differs from the Task24 project, so do not compare it with the table
above.

| Measurement (PostgreSQL, 200k-node fixture) | Flag off | Flag on |
| --- | --- | --- |
| `get_design_context`, one frame (`READS`) | 156 ms cached; 207 ms right after a write | **1.5 ms** warm; **2.0 ms** right after a write |
| Page-scoped commit, median of 30 (`WRITES`) | 636 ms (load 200, persist 34) | **468 ms** (load 29, persist 3) |
| Same commit, real project of 7,025 nodes | 28.5 ms | **22.5 ms** |
| Shadow mirror cost per commit (`SHADOW`) | – | 114 µs (17–26 µs on real projects); first load 76 ms |

Task41 phase 4 (same 200k fixture: 178,604 authored nodes, PostgreSQL, release, 30 runs after two warm-ups,
median / p95 over two rounds, load average 3.5–3.9): a commit validates only the batch's delta and the nodes that
depend on it (per-op checks, then the end-of-batch delta rules); the whole project is validated once per load, and
latest-revision full snapshots are copies of the resident project (the storage snapshot cache is gone).

| Case (`node_memory_writes_bench`) | 200k fixture | Validation | ~7k fixture (6,376 nodes) |
| --- | ---: | ---: | ---: |
| Small props edit, plain node | 2.1–2.5 / 3.8–4.7 ms | 0.01–0.02 ms | 1.0–1.2 / 1.3–2.6 ms |
| Props edit on a master child (929 instances) | 21.2–22.3 / 21.9–25.8 ms | 16–19 ms | 1.5–1.6 / 1.5–1.9 ms |
| Reparent of a 152-node section | 3.6–4.8 / 6.4–6.5 ms | 0.6–0.7 ms | 1.6–1.8 / 2.0–2.5 ms |
| Token edit reaching 890 instances | 20.6–25.3 / 22.5–29.0 ms | 15–22 ms | 1.5 / 1.7 ms |
| Note create / page create | 1.6–3.0 / 1.8–4.2 ms | 0.01 ms | 1.0–1.1 / 1.1–1.3 ms |
| Cold commit (load + admission + commit) | 1.32–1.38 / 1.98–2.40 s | – | 41–42 / 50–51 ms |
| `get_design_context`, storage part, one frame | 0.5 / 0.6 ms | – | 0.45–0.47 / 0.48–0.49 ms |
| Full snapshot, memory hit | 42–53 / 43–56 ms | – | 1.6 / 1.6 ms |
| Full snapshot, database read (`database_snapshot`) | 178–243 / 183–384 ms | – | 6.2–6.6 / 7.0–7.1 ms |
| First full read of a cold project (load + admission) | 1.16–1.35 / 1.56–2.12 s | – | 36–41 / 37–45 ms |

The same master-child edit took 36.5 ms in phase 1 and 31.8 ms in phase 2 (it was reported there as the "small props
edit"), and 988 ms on the former database-only path. The cold rows ran under more load than phase 3 (1.12–1.19 s
then; admission itself measured the same 825 ms in one run). Since
[Task 63](../tasks/63-load-without-full-validation.md) a load validates nothing by default, so both cold rows are
without their largest part; they were not measured again. RAM is about 1.25 KB per authored node (engine estimate;
1.6 KB of process footprint). Phase breakdown and engine-level numbers: [TASK41-REPORT.md](TASK41-REPORT.md) "Phase 3"
and "Phase 4".
The whole `get_design_context` MCP call on one frame (HTTP, read, scoped expansion and resolution, viewports,
diagnostics, JSON shaping; `crates/server/tests/design_context_bench.rs`, SQLite, release, on `bf4beaf`, load average
13–20): 2.77 / 2.98 ms at 200k and 3.32 / 3.64 ms at ~7k; right after a one-node commit, 3.62 / 4.14 ms and 4.29 /
4.86 ms. None of the Task41 numbers were rerun after the CodeRabbit review fixes of PR #5.
The Task28 stages that preceded the engine are described in the
[I3b](TASK28-I3B-REPORT.md), [I4](TASK28-I4-REPORT.md) and
[I5](TASK28-I5-REPORT.md) reports and the
[base verification](FAGENT-BASE-VERIFICATION.md).

**Viewer.** These numbers come from an Apple M3 Pro with a production build
([details](VIEWER.md#measurements--2026-11-17)). On a board of 12 frames and 4,945 nodes,
the Vello engine reaches "Scene rN" in 1.8–1.9 s, against 2.8–3.6 s for Canvas2D in the same run.
Panning at Fit draws in 13.3 / 13.8 ms (p50 / p95). No main-thread task exceeded 50 ms while
panning or zooming.
