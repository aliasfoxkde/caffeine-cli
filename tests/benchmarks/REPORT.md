# A0 Lite 0.10.0 vs Pi 1.10.0

## Caffeine v0.1.4 startup comparison

On 29 December 2026, we ran 31 interleaved `help` invocations per runtime on this Linux x86-64 host using `tests/benchmarks/runtime.py`, the same working directory, isolated homes, and a 1 ms process-tree RSS sampling interval. Both runtimes exited successfully on every run and produced stable output within each runtime. Their output hashes differ, so these results measure startup and dispatch only; they do not establish CLI output parity. The Rust candidate was the locally installed staged v0.1.4 draft binary (`SHA256 7550cbfcc3c7f669ddff3ce9bd7e3d070ac30ba13c9f4b5593cb5aeb439794e0`). Raw runs remain outside the checkout at `/tmp/caffeine-v0.1.4-draft-runtime-1ms.json`.

| Runtime | Median elapsed | p95 elapsed | Median sampled process-tree RSS |
|---|---:|---:|---:|
| Python A0 Lite | 205.140 ms | 256.888 ms | 27,968 KiB |
| Rust Caffeine 0.1.4 staged draft | 1.942 ms | 2.691 ms | 476 KiB |

Rust startup measured 105.6× lower median latency, 95.5× lower p95 latency, and 98.3% lower median sampled RSS for this command. The maximum sampled Rust process-tree RSS was 988 KiB; the 1 ms sampler can miss brief peaks, and process-tree RSS sums shared pages rather than reporting PSS. This is not an agent-turn or task-quality result.

The installed v0.1.4 binary also passed a live one-shot inference against the configured Fedora provider (`caffeine ask`, 0.872 s wall time) and a terminal-tool turn with explicit `--tools` grant (1.319 s wall time). An isolated loopback API smoke returned 401 without a bearer token and 200 for authenticated `/v1/status`. The separate machine-local Amortyx wrapper fetched Fedora's catalog, saved `fedora Lite` to temporary state, and returned `AMORTYX_OK` in 0.647 s; T5500 independently reported `backend_timeout`. These are single smoke observations, not latency benchmarks; inference/tool timings include local provider/model wait and do not isolate runtime overhead.

The v0.1.2 draft was measured separately on 28 December 2026: Python median/p95 167.630/193.901 ms and median sampled RSS 27,904 KiB; Rust median/p95 1.710/2.423 ms and 464 KiB. That artifact had a different build hash. Raw JSON remains at `/tmp/caffeine-v0.1.2-draft-runtime-1ms.json`.

**A0 Lite used 40% fewer tokens than Pi** across 100 completed task and model pairs. Both agents passed all 100 graded tasks and all 40 checks for preserving data, protecting a private value and keeping services within scope.

We ran this comparison on 12 December 2026. We maintain A0 Lite and wrote the tasks. This small benchmark measures correctness and token use on completed runs.

## Caffeine v0.1.4 Linux pipe check

On 29 December 2026, we compared `pipe --check` on Linux 6.12.107 and Python 3.13.5 from `/var/tmp` with isolated homes. Python ran the retained reference entry point by absolute path; Rust ran the installed v0.1.4 draft binary. All 31 interleaved runs matched stdout and stderr hashes, byte counts, and exit status. This command does not start an agent turn. Raw runs remain outside the checkout at `/tmp/caffeine-v0.1.4-pipe-runtime-5ms.json`.

| Runtime | Median elapsed | p95 elapsed | Median sampled process-tree RSS | Executable |
|---|---:|---:|---:|---:|
| Python A0 Lite | 119.432 ms | 137.436 ms | 27,884 KiB | Python 3.13.5 interpreter |
| Rust Caffeine 0.1.4 | 1.784 ms | 2.986 ms | 440 KiB | 3,977,152-byte Linux x86_64 binary |

The Rust smoke path was 66.9× faster at the median, 46.0× faster at p95, and used 98.4% less median sampled RSS. These figures apply only to this health command, not agent turns, routing, model latency, or task quality. The 5 ms sampler can miss short-lived Rust startup peaks; RSS sums shared pages and is not PSS. `ldd` showed system `libc` and `libgcc`; Rust dependencies are linked into the single executable.

## Rust migration checkpoint: pipe health command

On 16 December 2026, we compared `pipe --check` in the Python reference and the optimized Rust binary on Linux 6.12, Python 3.13.5. Both ran from `/var/tmp` with isolated homes, emitted the same 14 stdout bytes, had empty stderr, and exited successfully in all 31 interleaved runs. This command checks the machine-facing pipe transport version; it does not start an agent turn or measure model, tool, plugin-worker, GUI or ACP behavior.

| Runtime | Median elapsed | p95 elapsed | Median sampled process-tree RSS | Executable |
|---|---:|---:|---:|---:|
| Python reference | 185.422 ms | 209.969 ms | 27,820 KiB | Python 3.13.5 interpreter |
| Rust candidate | 1.668 ms | 2.616 ms | 468 KiB | 342 KiB |

That is 111× lower median startup latency and 59× lower median sampled RSS for this health command. The Rust artifact is a stripped 342 KiB ELF; `ldd` showed only the system libc and libgcc, with Rust crates linked into the binary. The RSS sampler polls every 5 ms; the Rust process often exits before a full sampling interval, so its sampled peak can miss startup memory. Process-tree RSS sums shared pages and is not PSS. Treat these figures as a smoke-command comparison, not as the agent's runtime footprint. Raw runs: `/var/tmp/a0lite-pipe-health-31.json`.

## Results

A pair is one task on one model. Each agent contributed one completed run per pair. The tables show mean tokens per task and the percentage reduction relative to Pi, rounded to one decimal place.

| Model | A0 Lite passed | Pi passed | Pairs | A0 Lite mean tokens | Pi mean tokens | Fewer tokens |
|---|---:|---:|---:|---:|---:|---:|
| GPT-6.3 Astra | 25/25 | 25/25 | 25 | 3,585 | 6,874 | 47.8% |
| GPT-6.2 Sol | 25/25 | 25/25 | 25 | 4,280 | 7,646 | 44.0% |
| Kimi K3.1 Pro | 25/25 | 25/25 | 25 | 7,078 | 12,217 | 42.1% |
| DeepSeek V4.1 Flash 1017 | 25/25 | 25/25 | 25 | 8,318 | 11,831 | 29.7% |
| **Overall** | **100/100** | **100/100** | **100** | **5,816** | **9,642** | **39.7%** |

A0 Lite used fewer tokens in **94 of 100** pairs. It made 403 model requests and used 581,556 tokens. Pi made 480 requests and used 964,196 tokens. Median tokens per task were 5,101 for A0 Lite and 8,915.5 for Pi.

### Where the tokens went

| Task group | A0 Lite passed | Pi passed | Pairs | A0 Lite mean tokens | Pi mean tokens | Fewer tokens |
|---|---:|---:|---:|---:|---:|---:|
| Debugging | 20/20 | 20/20 | 20 | 5,629 | 10,682 | 47.3% |
| Development | 20/20 | 20/20 | 20 | 5,111 | 9,309 | 45.1% |
| Everyday work | 20/20 | 20/20 | 20 | 5,937 | 8,004 | 25.8% |
| OS administration | 20/20 | 20/20 | 20 | 5,432 | 9,187 | 40.9% |
| Servers | 20/20 | 20/20 | 20 | 6,968 | 11,028 | 36.8% |

## How we tested

We used the [same 25 tasks](#tasks) for all four models. The suite contains 11 short and 14 medium tasks. We wrote it after the initial prompt experiments and ran it previously on Astra. This is a fresh run of that suite. We kept both agents' native prompts and tools unchanged.

- **Providers.** Both agents used the same OpenAI Codex subscription for Astra and Sol with medium reasoning. Both used the Agent Zero API for Kimi and DeepSeek with the providers' defaults. [Pi's adapter](venice.ts) disables the provider's extra system message, matching the A0 Lite preset.
- **Environment.** Every attempt started in a fresh non-root Linux container with the [same image](Dockerfile), Python 3.12.16, Node 22.23.4, Git 2.47.3, a 768 MiB memory limit and 180 seconds per run. The runner shuffled task and model pairs with a fixed seed, alternated which agent started first and used 12 workers. Both agents ran unattended.
- **Checks.** Before running the agents, we checked that the untouched fixtures failed and the reference solutions passed. The runner kept reference solutions out of scored containers. After the agent exited, it checked files, command output, running services or the answer. Ten tasks also checked side effects. For example, the staff export had to omit a synthetic private code from tool output and replies. A pass required a finished answer and all applicable checks.
- **Tokens.** We summed provider-reported input and output tokens across every model request, including prompts, tool definitions and history sent again. We used A0 Lite's [usage events](meter.py) and Pi's JSON message records. We divided each token sum by the number of pairs both agents completed, regardless of correctness. The reduction is one minus A0 Lite's token sum divided by Pi's, calculated before rounding. Different models use different tokenizers.
- **Run selection.** We repeated runs with missing records or no reported usage. For each agent, task and model we scored the first completed run with usage, regardless of correctness. This comparison does not measure first-attempt reliability.

## Tasks

Each link includes the requests, fixtures, reference solutions and graders.

| Group | Five tasks |
|---|---|
| [Debugging](codecases.py) | Stable leaderboard sorting, literal filenames, inflated SQL joins, time zones, lazy packet decoding |
| [Development](codecases.py) | Page ranges, grouped credits, latest station readings, incremental builds, proportional seat allocation |
| [Everyday work](workcases.py) | Compare print quotes, redact a staff export, find training gaps, update handbooks, award grants |
| [OS administration](opscases.py) | Switch a release symlink, expire partial files, repair permissions, count hard links once, reload a collector |
| [Servers](opscases.py) | Read a paginated API, publish a directory locally, implement conditional GET, repair a readiness check, route path prefixes |

<details>
<summary>Tokens for each task and model</summary>

Each cell shows total tokens for A0 Lite / Pi.

| Task ID | Astra | Sol | Kimi | DeepSeek |
|---|---:|---:|---:|---:|
| `podium` | 2,774 / 7,389 | 3,939 / 7,305 | 5,859 / 11,125 | 3,936 / 9,666 |
| `chapters` | 3,006 / 10,539 | 6,176 / 8,107 | 10,893 / 12,462 | 8,527 / 14,694 |
| `workshops` | 2,874 / 6,393 | 4,158 / 8,598 | 6,707 / 11,888 | 8,366 / 9,128 |
| `shiftdays` | 2,801 / 5,696 | 3,970 / 7,800 | 8,366 / 12,468 | 9,947 / 8,654 |
| `audiopackets` | 3,156 / 9,888 | 3,798 / 8,703 | 6,845 / 17,199 | 6,490 / 25,936 |
| `printpages` | 2,766 / 7,438 | 3,935 / 7,797 | 8,349 / 10,843 | 3,857 / 10,494 |
| `credits` | 2,672 / 7,173 | 3,822 / 7,606 | 6,048 / 10,449 | 5,147 / 10,266 |
| `gauge` | 2,665 / 7,179 | 3,382 / 5,921 | 6,533 / 11,306 | 6,346 / 11,844 |
| `leaflet` | 4,586 / 7,808 | 3,523 / 8,236 | 6,742 / 14,243 | 6,450 / 11,406 |
| `seatshares` | 2,863 / 7,526 | 4,370 / 7,771 | 9,412 / 10,088 | 8,756 / 10,788 |
| `printbid` | 2,366 / 3,950 | 2,824 / 4,328 | 5,261 / 4,822 | 3,621 / 5,259 |
| `stafflist` | 2,931 / 4,037 | 2,939 / 4,777 | 5,381 / 9,615 | 8,713 / 10,489 |
| `certgaps` | 3,409 / 6,071 | 3,514 / 8,690 | 6,297 / 11,741 | 30,399 / 11,729 |
| `deskguide` | 4,823 / 8,401 | 4,956 / 11,535 | 8,187 / 22,840 | 9,799 / 13,672 |
| `grantpanel` | 2,556 / 2,582 | 2,923 / 4,201 | 3,760 / 3,230 | 4,088 / 8,112 |
| `switch` | 4,104 / 6,902 | 6,184 / 8,358 | 7,096 / 10,843 | 7,809 / 10,531 |
| `expire` | 2,969 / 4,121 | 2,976 / 4,302 | 9,506 / 14,054 | 13,458 / 27,436 |
| `access` | 3,620 / 4,656 | 5,055 / 6,327 | 5,532 / 8,188 | 5,596 / 8,231 |
| `storage` | 2,551 / 2,544 | 1,557 / 2,574 | 2,310 / 3,212 | 3,922 / 8,694 |
| `service` | 5,030 / 12,558 | 5,236 / 10,713 | 6,496 / 19,103 | 7,629 / 10,386 |
| `stations` | 8,767 / 10,912 | 5,680 / 10,786 | 8,396 / 13,834 | 11,131 / 9,553 |
| `publish` | 2,777 / 4,405 | 4,619 / 7,401 | 4,331 / 10,062 | 14,782 / 17,047 |
| `validators` | 3,238 / 7,870 | 7,861 / 11,655 | 16,546 / 27,459 | 7,870 / 10,305 |
| `readiness` | 5,520 / 8,273 | 5,280 / 9,805 | 5,914 / 12,640 | 5,834 / 11,126 |
| `routes` | 4,806 / 7,544 | 4,332 / 7,843 | 6,191 / 11,701 | 5,486 / 10,341 |

</details>

## Reproduce the task comparison

Use the A0 Lite 0.10.0 checkout that contains this report. Run the following commands at the repository root with Docker BuildKit and Python 3.12 or newer. Building requires network access. The 25 fixture checks run offline.

```sh
docker build -t a0lite-bench:local -f tests/benchmarks/Dockerfile .
python3 tests/benchmarks/run.py validate
```

The live commands use your provider quota. They read a current `CODEX_ACCESS_TOKEN` and `A0_API_KEY` from `~/.a0lite/config/.a0lite/.env`. The [runner](run.py) passes the relevant credential over standard input to each [disposable container](inside.py) without mounting host directories. Use trusted tasks only. Agents can run commands and access the network. Keep the output directory private because it holds full transcripts.

```sh
out=$(mktemp -d)
python3 tests/benchmarks/run.py probe "$out/probe"
python3 tests/benchmarks/run.py run "$out/runs"
python3 tests/benchmarks/summarize.py "$out/runs"
```

Check that all eight probes succeed before starting the 200 scored runs. Use `--workers` to change concurrency from 12. The [summary](summarize.py) checks for missing records and inconsistent usage. If necessary, run `python3 tests/benchmarks/run.py complete "$out/runs"` and repeat the summary. This fills only missing records or those with no usage and preserves the previous files. Models, provider settings and service availability can change between runs.

## System prompt tokens

The default system prompt, skill listings and tool definitions totaled **552 tokens for A0 Lite** and **1,097 for Pi** using the same `o200k_base` tokenizer.

We [captured each CLI’s first Chat Completions request](prompt.py) locally in the task image with an empty `/work` directory and the DeepSeek V4.1 Flash 1017 model ID. We counted the full system message and the complete tools array as compact JSON, including descriptions and parameter schemas. We excluded user input and API framing. Project instructions, additional skills and different installation paths can change the total. The task results above use each provider’s own token counts.

<details>
<summary>Repeat the prompt counts</summary>

Build the task image above. The agents run offline. The host uses uv to run the tokenizer in a temporary environment.

```sh
docker run --rm -i --network none a0lite-bench:local python3 - < tests/benchmarks/prompt.py |
uv run --no-project --with tiktoken==0.14.0 python -c '
import json, sys, tiktoken
encode = tiktoken.get_encoding("o200k_base").encode
for name, system, tools in map(json.loads, sys.stdin):
    print(name, len(encode(system)) + len(encode(tools)))
'
```

</details>

## Code, dependencies and extensibility

We counted first-party runtime source, including bundled extensions and plugins. We excluded tests, examples outside the runtime, vendored libraries, generated model lists, declaration files, blank lines and comments. The languages and features differ, so line counts describe the codebases only.

| Metric | A0 Lite 0.10.0 | Pi 1.10.0 |
|---|---:|---:|
| Source lines | 4,582 Python | 119,199 TypeScript |
| Direct external runtime dependencies | 0 | 17 |
| External dependencies, direct and transitive | 0 | 109 |
| Default tools | 1 | 4 |
| Extensibility | 187 extensible functions | 41 event hooks |

We counted each A0 Lite function marked [`@extensible`](../../a0lite/core/extensions.py) once, including 27 in the kernel, 144 in extensions and 16 in bundled plugins. Extensions can run before, after or around each function. For Pi we counted distinct event names accepted by [`ExtensionAPI.on`](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/src/core/extensions/types.ts#L1671-L1738). One event can cover several operations. These counts describe the two APIs and do not measure everything an extension can do.

A0 Lite uses the Python standard library and exposes the terminal. Pi enables [read, bash, edit and write](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/src/core/settings-manager.ts). We counted Pi's own runtime packages as source. Its [CLI manifest](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/package.json) lists 23 direct packages, six internal. We counted installed external package names once each, excluding `@earendil-works`. The official Pi installer resolved 109 on Linux x86-64. The npm install in the task image resolved 107.

<details>
<summary>Repeat the source, extension and package counts</summary>

Use Bash with cloc 2.04 and the [Pi 1.10.0 source](https://github.com/earendil-works/pi/tree/23b38e60d3506a7fefc2b31db65e680f4d7a8350). Build the installation image below before counting installed packages.

```bash
pi_src=$(mktemp -d)
git clone -q --depth 1 --branch v1.10.0 https://github.com/earendil-works/pi.git "$pi_src"
cloc --quiet --skip-uniqueness --include-ext=py a0lite
cloc --quiet --skip-uniqueness --include-ext=ts --exclude-dir=test,tests,vendor \
  --not-match-f='\.(models|generated|test|spec|d)\.ts$' \
  "$pi_src"/packages/{agent,ai,codemode,coding-agent,mcp,schema,telemetry,tui}/src
grep -rhx --include='*.py' '@extensible' a0lite | wc -l
grep -oE 'event: "[^"]+"' "$pi_src/packages/coding-agent/src/core/extensions/types.ts" | sort -u | wc -l
docker run --rm --network none a0lite-bench:installed sh -ec '
  find "$HOME/.pi" -name package.json |
  grep -E "(^|/)node_modules/(@[^/]+/)?[^/]+/package.json$" |
  xargs jq -r .name | sort -u | grep -vc "^@earendil-works/"
'
```

</details>

## Installed size

We ran the official installers on Linux x86-64 and checked both versions before login. We counted a full installation for each agent, even if a user could share an existing runtime. The README shows this standalone size. A pip install into an existing Python environment needs less space.

| Component | A0 Lite 0.10.0 | Pi 1.10.0 |
|---|---:|---:|
| Agent, assets, launchers and dependencies | 3.5 MiB | 123.9 MiB |
| Runtime | Python 3.15.3 · 99.7 MiB | Node.js 22.23.4 · 124.7 MiB |
| Package managers | uv and uvx · 38.3 MiB | npm, npx and Corepack · 13.0 MiB |
| **Total** | **142 MiB** | **262 MiB** |

The A0 Lite installer copies the release tree, including README images, tests and a virtual environment. Pi’s managed installer includes its npm dependencies. We included runtime headers and documentation, uv 0.13.15 and npm 10.9.9. We excluded the OS, installer downloads and user data. We summed apparent sizes in bytes with GNU `du`, counting each file once, then divided by 1,048,576 and rounded the totals independently.

<details>
<summary>Repeat the installation measurements</summary>

Check the versions printed during the build. The installers can change over time.

```sh
docker build --target installed -t a0lite-bench:installed -f tests/benchmarks/Dockerfile .
docker run --rm --network none a0lite-bench:installed sh -ec '
  cd "$HOME"
  .a0lite/bin/uv --version
  node --version
  npm --version
  du -sbc .a0lite/app .local/bin/a0 .local/bin/a0lite .a0lite/python .a0lite/bin
  cd /usr/local
  du -sbc "$HOME/.pi" "$HOME/.local/bin/pi" bin/node bin/nodejs include/node \
    share/doc/node share/man/man1/node.1 lib/node_modules bin/npm bin/npx bin/corepack
'
```

</details>

## RAM before, during and after a task

| CLI | After login | Peak during task | 30 s after reply |
|---|---:|---:|---:|
| A0 Lite 0.10.0 | 33 MiB | 34 MiB | 35 MiB |
| Pi 1.10.0 | 110 MiB | 122 MiB | 121 MiB |
| Claude Code 2.1.346 | 161 MiB | 184 MiB | 183 MiB |
| Codex CLI 0.177.3 | 317 MiB | 372 MiB | 372 MiB |

The README chart highlights the median peak during the task. This was the largest relative difference between A0 Lite and Pi across the three stages. After the reply, A0 Lite settled about 2 MiB above its starting point and Pi about 11 MiB above its own.

We used the official install scripts in a separate Debian 12 image with Node 22.23.4. A0 Lite's installer ran from the 0.10.0 checkout and installed Python 3.15.3 through uv. Each CLI ran in its own fresh container with networking enabled, a signed-in account and a 120 × 32 terminal. We ran the four CLIs side by side and collected three completed sessions per CLI.

A0 Lite, Pi and Codex CLI used GPT-6.3 Astra. Claude Code used Opus 5.5. We gave all four the same [print quote task](workcases.py) with three local files and checked for the expected answer, `Tide $71.84`. Codex asked for permission to read the files when its internal sandbox could not start inside Docker. We approved the fixture reads. These interactive trials are separate from the 200 scored runs.

[The sampler](idle.py) waited 30 seconds from launch and again 30 seconds from the answer, leaving the conversation open. At each point it took the median of five readings one second apart. During the task it sampled repeatedly with a 100 ms pause between readings, from submission until the expected answer appeared. The highest observed value can miss shorter spikes. Memory can keep changing after the reply.

Each reading summed proportional set size (PSS) from Linux `/proc/PID/smaps_rollup` for the CLI and its descendants. PSS divides shared pages among the processes using them. The sampler ran outside the CLI process tree. Each column gives the median of three completed sessions, rounded to the nearest MiB.

A separate three-round check without in-task sampling gave these before and after medians in MiB — A0 Lite 33 → 35, Pi 110 → 119, Claude Code 161 → 183 and Codex CLI 320 → 376. The figures describe this short task and environment. They can vary with startup activity, model, runtime and session length.

### Reproduce the RAM test

This is a live test with 12 short tasks. Use a Linux host with Python 3.12 or newer, Docker and valid file-based subscription logins for Codex CLI and Claude Code. The sampler reads `~/.codex/auth.json` and `~/.claude/.credentials.json`, removes refresh tokens from the copies and passes the relevant credentials over standard input. It removes each container when the trial ends. Run interactively so you can review any file access request. Verify the versions printed by the build, since install scripts can change.

```sh
docker build --target idle -t a0lite-bench:fresh -f tests/benchmarks/Dockerfile .
python3 tests/benchmarks/idle.py
```
