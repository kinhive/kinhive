# Early Connection Auth Roadmap (Analysis)

## Status

- State: Analysis complete
- Execution: Blocked on transport/runtime constraints
- Priority: Medium

## Question

Can we reject untrusted peers before TLS handshake completion to reduce endpoint visibility?

## Findings

- Current iroh/noq/rustls stack does not provide true pre-TLS reject hooks for generic direct inbound peers.
- `after_handshake` auth is defense-in-depth only (endpoint already responded).
- `IncomingFilter` is the best near-term mechanism:
  - Early filtering by source address for direct paths.
  - Fast `endpoint_id` filtering for relay paths.

## Recommended Path

1. Implement `IncomingFilter` allowlist strategy.
2. Retain existing `after_handshake` guard as fallback.
3. Prototype validation-token strategy only if stealth requirements remain unmet.

## Why This Is Analysis (Not Active Story Yet)

- Requires security-product decision on stealth goals and trade-offs.
- Needs explicit acceptance criteria around scanner behavior and false-positive risk.

## Next Trigger to Promote to Story

- Security roadmap assigns owner and target milestone for connection-stealth hardening.
