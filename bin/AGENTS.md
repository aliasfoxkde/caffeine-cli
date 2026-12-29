# Launchers

## Purpose

Own small command wrappers installed beside the native Caffeine binary.

## Ownership

- `caffeine-amortyx` is a standalone client for the local Fedora and T5500 model endpoints. It lists live `/v1/models` catalogs, saves an explicit backend/model selection, and sends direct chat-completion requests. It must not invoke the base `caffeine` CLI.
- The combined `models` view probes Fedora and T5500 independently and reports each result; it returns exit 2 if either catalog is unavailable or invalid. Errors distinguish DNS, connection, timeout and HTTP failures. An explicit backend query reports only that backend's result.
- `status [--json]` reads both `/v1/status` and the selected model's current catalog entry; report service health separately from model flags because catalog `served` does not prove whether a request can load and run the model.
- `a0lite-amortyx` is the retained Python reference launcher; its implementation and credential behavior remain documented under `.a0lite/AGENTS.md`.

## Local Contracts

- Keep wrappers thin and bound model catalog, prompt (64 KiB measured as UTF-8 bytes), response, and timeout sizes.
- The Amortyx wrapper defaults to Fedora `192.168.0.202:8082` and T5500 `192.168.0.203:8082`; endpoint environment overrides support isolated tests and machine changes.
- Never route through the base `caffeine` executable. Do not silently switch hosts or models after a request failure.
- Persist only the chosen backend and model in a private atomic selection file. Do not store credentials or expose provider reasoning.

## Work Guidance


## Verification

- Run `sh -n bin/caffeine-amortyx`.
- Verify model catalogs, selection persistence, and a bounded chat-completion request against loopback fixtures; then smoke-test the configured Fedora/T5500 endpoints when available.

## Child DOX Index

None.
