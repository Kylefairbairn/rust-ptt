# Security policy

## Scope

rust-ptt is intended for voice communication between trusted peers on a reachable local network.

Voice mode uses an established Noise protocol with a pre-shared key. Text mode is deliberately unencrypted and unauthenticated.

The shared key authenticates access to voice mode, but network metadata such as peer addresses, packet timing, and traffic volume may still be visible. The application is not designed to hide identity or metadata, traverse arbitrary NAT, or replace a full conferencing security review.

## Reporting a vulnerability

Please do not post credentials, real keys, packet captures containing sensitive data, or exploitable details in a public issue.

Open a private security report through the repository hosting service when available. If private reporting is unavailable, contact the maintainer through the address listed on the GitHub profile and include:

- The affected version or commit.
- The platform and operating system.
- Reproduction steps that do not include real secrets.
- The potential impact.

Allow reasonable time for investigation before publicly disclosing a confirmed issue.
