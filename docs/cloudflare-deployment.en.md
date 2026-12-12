# Cloudflare Worker Deployment

## One-click deployment

The repository root contains the Wrangler configuration and the `package.json` used by Workers Builds. Configure Cloudflare with:

- Root directory: the repository root `/`
- Build command: `npm run build`
- Deploy command: `npm run deploy`

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https%3A%2F%2Fgithub.com%2Ftagebot%2Ftagebot)

Select the button, sign in to Cloudflare and GitHub, choose a repository and Worker name, and authorize the setup. Cloudflare copies the public source repository to your GitHub account, creates a Workers Builds project, provisions the D1 database declared in `wrangler.jsonc`, and replaces its placeholder ID. Deploy buttons require a public GitHub or GitLab repository.

Before upgrading an existing Workers Builds project, confirm the Worker name it currently deploys. The Wrangler default is now `tagebot-bot`; changing from the old `teleops-bot` name may create a new Worker, and Cloudflare does not automatically move custom domains, routes, or secrets. Keep the existing non-placeholder `database_id` to continue using the same D1 database. Do not remove the old Worker until the new Worker, secrets, domain/routes, and webhook have been verified.

The build command installs the web dependencies and builds the Vue app, then runs `scripts/build-worker-cf.sh` to prepare Rust/Wasm and compile the Worker. Rust is not preinstalled in the default Workers Builds image. The script installs stable Rust, the `wasm32-unknown-unknown` target, and a pinned `worker-build` release.

The deploy command applies pending D1 migrations with `wrangler d1 migrations apply DB --remote` before publishing the Worker. It uses the `DB` binding name so the database can be renamed during setup. Keep the generated repository and the D1 ID that Cloudflare writes to its `wrangler.jsonc`; later pushes to the production branch will keep using that database.

After the first deployment, disable automatic PR/Preview deployments in Workers Builds or create and bind a separate D1 database for Preview. Do not let Preview Workers connect to production data.

## Required settings after the first deployment

1. Set a unique `APP_SECRET`. If the setup flow asks for this secret, generate a new value with `openssl rand -hex 32`; do not use the example placeholder. If the setup flow did not collect it, open the Worker in the Cloudflare dashboard and add `APP_SECRET` under **Settings → Variables and Secrets** as a **Secret**.
2. Set `vars.PUBLIC_URL` in `wrangler.jsonc` to the public HTTPS origin of your Worker, such as `https://<worker-name>.<account-subdomain>.workers.dev`, or to your custom domain. Commit the change and wait for Workers Builds to deploy it. This URL is used for management-panel and webhook links.
3. Sign in to the admin panel, add your Telegram bot, configure its webhook, and verify that it can access the intended groups.

`APP_SECRET` encrypts sensitive values such as bot tokens and AI keys stored in the database. Keep the same secret across upgrades; replacing it makes existing encrypted values unreadable. `.dev.vars.example` is only a prompt for local development or deployment setup. Never commit a real secret.

## Manual deployment

You need Node.js 22.19 or a newer 22.x release, npm, Wrangler, and a Cloudflare account. The project script installs Rust on Linux build machines that do not have it. The build machine must be able to access npm and Rust package sources. On Windows, run the build script through WSL.

```bash
npm ci
npx wrangler login
npx wrangler d1 create tagebot-db --update-config
```

Set `vars.PUBLIC_URL` in `wrangler.jsonc` before the first release. The first deployment creates the Worker. After it is published, add the secret, apply the database migrations, and publish again:

```bash
npm run build
npx wrangler deploy
npx wrangler secret put APP_SECRET
npm run db:migrate
npx wrangler deploy
```

For later upgrades, run:

```bash
npm run build
npm run deploy
```

`npm run deploy` applies pending D1 migrations and then deploys the Worker. When using Workers Builds, do not run these commands manually; use the Build and Deploy commands listed above.

## Scope and limitations

- The Cloudflare version uses D1 and does not connect to Docker's PostgreSQL database. Switching platforms does not migrate data from SQLite or PostgreSQL.
- Critical transactions for points, check-ins, and message points are not currently supported by the D1 backend. Do not use the Cloudflare version for production accounting or workflows that depend on those transactions. See the main [runtime limitations](../README.md#运行范围) before deploying.
- AI auto-replies are not supported by the Cloudflare Worker. Use the Docker deployment for this feature.
- Telegram webhooks require a publicly reachable HTTPS URL. Set `PUBLIC_URL`, then configure the webhook again in the admin panel.
- Use one Worker for each production D1 database. Do not connect preview or test Workers to the production D1 database.
- Check the target D1 account and database before the first deployment and before schema changes. Wrangler records applied migrations; do not delete or rename migrations that have already been applied.

## Troubleshooting

### `APP_SECRET is required` or the example placeholder is rejected

Add a unique `APP_SECRET` Secret under the Worker's **Settings → Variables and Secrets**, then deploy again.

### D1 is missing or `database_id` is required

One-click setup should provision D1 and write its ID into the copied `wrangler.jsonc`. For manual deployment, run `npx wrangler d1 create tagebot-db --update-config`, confirm that the `DB` binding has an ID, and then apply migrations and deploy.

### The app loads but API calls fail or report missing tables

Check the Cloudflare Build log for `npm run build` and the Deploy log for `npm run db:migrate`. The Deploy command must be `npm run deploy`, and the Workers Builds root directory must be the repository root.

### `/panel` or webhook URLs are wrong

Set `vars.PUBLIC_URL` in `wrangler.jsonc` to the current HTTPS Worker origin, without a path, commit it, and wait for the next deployment.

## Official Cloudflare references

- [Deploy to Cloudflare buttons](https://developers.cloudflare.com/workers/platform/deploy-buttons/)
- [Workers Builds configuration](https://developers.cloudflare.com/workers/ci-cd/builds/configuration/)
- [Workers Builds build image](https://developers.cloudflare.com/workers/ci-cd/builds/build-image/)
- [Rust on Workers](https://developers.cloudflare.com/workers/languages/rust/)
- [D1 migrations](https://developers.cloudflare.com/d1/reference/migrations/)
