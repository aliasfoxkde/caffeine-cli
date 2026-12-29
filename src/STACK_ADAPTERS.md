# Caffeine-cli Stack Adapter Design

These are target adapter boundaries. The Rust crate should remain independent of Amortyx, OpenCodifier and `llm.asm`; use versioned local protocols so each project can evolve independently. The current provider client implements the OpenAI-compatible chat boundary. MCP stdio currently exposes status, models, and prompt-only ask via the native command paths; the local API, ACP, shared typed request/event core, and stack-specific decision adapters remain in the delivery plan.

Keep decision support and language generation as separate, optional interfaces when those runtime contracts are implemented.

## OpenCodifier

- Implement an optional `DecisionProvider` for OpenCodifier's typed `/v1/decide` API. It handles structured routing, classification, and bounded choice questions; it does not replace chat completions.
- Check `/v1/healthz` and `/v1/capabilities` at startup or first use. Validate the negotiated schema/version before sending requests.
- Accept only schema-valid responses. Preserve decision trace and metrics in structured logs, but do not expose hidden reasoning. `verify` and `abstain` return a typed result to the caller; they never trigger an irreversible action or silently switch to another model.
- Keep deterministic local rules first when they are cheaper and equally reliable. Measure latency, cache hit rate, accept/verify/abstain rates, and task accuracy against the same fixtures before enabling a route by default.

## Amortyx

- Use the configured OpenAI-compatible chat-completions endpoint through the normal `ModelProvider` interface. Preserve the selected provider, model, headers, timeouts, streaming, and error behavior.
- The machine-local `caffeine-amortyx` utility is a separate direct client with Fedora and T5500 endpoint defaults; its combined model view probes both catalogs independently and reports partial availability (exit 2 if either catalog fails). It returns stable DNS, connection, timeout, HTTP and catalog validation error codes. `status [--json]` exposes backend `/v1/status` fields separately from the selected model's catalog flags; do not infer request readiness from a catalog `served` value alone. Explicit backend queries return that backend's result. It persists explicit backend/model selection and must not invoke the base `caffeine` executable or silently fail over.
- Keep endpoint defaults overridable for this local wrapper. Do not hard-code credentials or include them in its selection state.
- Treat local availability and advertised models as runtime facts: probe health or models before reporting a route as ready. If the selected provider fails, return its typed failure; do not silently switch providers or replay a streamed request.
- Treat Amortyx as an optional routing/optimization backend. The baseline Caffeine runtime must still work with a direct configured provider if Amortyx is absent.

## `llm.asm`

- Prefer its OpenAI-compatible local server as a `ModelProvider` backend instead of linking architecture-specific assembly or GPU code into Caffeine-cli.
- Negotiate actual models and features at runtime. The current repository documents an x86-64 Linux engine and server adapter; do not assume it runs on ARM, Windows, mobile or WASM, and do not assume a model family is implemented because an OpenAI-compatible endpoint exists.
- Keep this integration optional. The default startup path must not download model weights, start a GPU server, or block on an unavailable local endpoint.
- Measure local time-to-first-token, decode throughput, quality, CPU/GPU memory and power separately from remote-provider latency. Verify the same prompts and sampling parameters before comparing.

## OpenCodifier and routing policy

- Use OpenCodifier only for bounded structured decisions such as provider/tool routing or classification; use chat-completions for language generation and tool planning.
- A decision result must be schema-valid. `verify` and `abstain` go to a configured model or user/automation response path; they never authorize a side effect.
- Make route selection before dispatch: validated deterministic policy for decisions it can fully resolve, OpenCodifier for configured typed decisions, or the configured language model. If the selected route is unavailable or abstains, return that outcome to the caller instead of silently substituting a different route.
- Cache only pure decisions with a complete key over schema, policy, input and plugin versions. Bound cache size and age; never reuse a decision across authorization contexts.
- Record route, reason code, elapsed time, retryability and cache result. Do not log prompts, secrets or hidden reasoning by default. A retry requires an explicit policy and proof that the operation has not emitted partial output or caused side effects.

## Shared runtime

Front ends depend on `ModelProvider` and `DecisionProvider` traits, not network clients. CLI, MCP, ACP, local GUI clients and a future authenticated remote frontend share one agent/request/event layer. A remote listener is off by default; enabling one requires authenticated transport and explicit session authorization.
