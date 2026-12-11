# setup-opencode

Exchanges the GitHub Actions OIDC token for an OpenCode Console API key and
exports `OPENCODE_API_KEY` to subsequent steps in the same job.

The client ID is the repository variable `OPENCODE_OIDC_CLIENT_ID`; it is a
public identifier, not a secret, and must not be hardcoded in workflow files.

## Required permissions

Grant `id-token: write` only to jobs that call this action:

```yaml
permissions:
  id-token: write
  contents: read
```

## Usage

```yaml
jobs:
  opencode:
    runs-on: ubuntu-latest
    permissions:
      id-token: write
      contents: read
    steps:
      - name: Check out source
        uses: actions/checkout@08c6903cd8c0fde910a37f88322edcfb5dd907a8 # v5.0.0
        with:
          persist-credentials: false

      - name: Sign in to OpenCode
        uses: ./.github/actions/setup-opencode
        with:
          client-id: ${{ vars.OPENCODE_OIDC_CLIENT_ID }}

      # OPENCODE_API_KEY is now available to later steps in this job.
```

`id-token: write` is required because the action reads
`ACTIONS_ID_TOKEN_REQUEST_TOKEN` and `ACTIONS_ID_TOKEN_REQUEST_URL`. Without it,
the action fails closed instead of emitting a key.
