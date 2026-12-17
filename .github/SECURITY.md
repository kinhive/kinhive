# Security Policy

## Supported Versions

Security fixes land on `main` and in the container images built from it. Older commits, tags and images are not supported.

## Reporting a Vulnerability

Please do not report security vulnerabilities through public issues, discussions or pull requests.

Report them privately through GitHub's vulnerability reporting form: <https://github.com/kinhive/kinhive/security/advisories/new>.

Include the affected component (backend, web, sync protocol, container image, deployment scripts), reproduction steps, and the impact you expect. Reports are read by the maintainer and answered on a best-effort basis; please allow time for a fix before public disclosure.

## Scope

In scope: the code and configuration in this repository (`packages/`, `infra/`, `scripts/`, `docker-compose*.yml`) and the container images built from it by CI.

Out of scope: vulnerabilities in third-party dependencies (report them upstream; Dependabot tracks known advisories here) and deployments run by third parties.
