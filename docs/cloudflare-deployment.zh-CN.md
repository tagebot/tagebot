# Cloudflare Worker 部署说明

## 一键部署

项目根目录包含 Cloudflare Wrangler 配置和 `package.json`。Cloudflare Workers Builds 应使用以下配置：

- 根目录：仓库根目录 `/`
- Build command：`npm run build`
- Deploy command：`npm run deploy`

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https%3A%2F%2Fgithub.com%2Ftagebot%2Ftagebot)

点击按钮后登录 Cloudflare 与 GitHub，选择仓库名称和 Worker 名称并完成授权。Cloudflare 会将公开源码仓库复制到您的 GitHub 账号、创建 Workers Builds，并按 `wrangler.jsonc` 配置创建 D1 数据库并替换占位 ID。部署按钮仅支持公开的 GitHub 或 GitLab 仓库。

已有 Workers Builds 项目升级前，请先核对项目实际部署的 Worker 名称。当前 Wrangler 默认名称为 `tagebot-bot`；从旧名称 `teleops-bot` 切换时，Cloudflare 可能创建新的 Worker，不会自动迁移自定义域名、路由或密钥。继续使用原 D1 时保留现有的非占位 `database_id`；完成新 Worker 的密钥、域名/路由和 Webhook 核对前，不要删除旧 Worker。

构建命令会安装 Web 依赖并构建 Vue 页面，然后通过 `scripts/build-worker-cf.sh` 准备 Rust/Wasm 工具链并编译 Worker。Cloudflare Workers Builds 默认环境没有预装 Rust；项目脚本会安装 Rust stable、`wasm32-unknown-unknown` 目标和固定版本的 `worker-build`。

部署命令先运行 `wrangler d1 migrations apply DB --remote`，再发布 Worker。这里使用 `DB` 绑定名，允许部署时自定义数据库名称。保留按钮生成的仓库和 `wrangler.jsonc` 中 Cloudflare 写入的数据库 ID，后续推送到生产分支会继续使用同一数据库。

首次部署后先关闭 Cloudflare Workers Builds 的 PR/Preview 自动发布，或为 Preview 单独创建并绑定 D1；不要让预览 Worker 连接生产数据库。

## 首次部署后的必需设置

1. 设置唯一的 `APP_SECRET`。如果部署向导显示此密钥输入项，请使用 `openssl rand -hex 32` 生成新值；不要使用示例占位值。若向导未收集该值，在 Cloudflare Dashboard 的 Worker → **Settings → Variables and Secrets** 中新增 `APP_SECRET`，类型选择 **Secret**。
2. 在 `wrangler.jsonc` 的 `vars.PUBLIC_URL` 中填写 Worker 的公网 HTTPS 地址，例如 `https://<worker-name>.<account-subdomain>.workers.dev`，或已绑定的自定义域名；提交修改后等待 Workers Builds 完成部署。该地址用于管理面板和 Webhook 链接。
3. 登录管理后台，添加 Telegram Bot，配置 Webhook，并核对机器人能访问所需群组。

`APP_SECRET` 用于加密数据库中的 Bot Token、AI 密钥等敏感值。升级时必须保留原密钥；更换密钥会导致已有密文无法解密。示例文件 `.dev.vars.example` 仅用于本地开发或部署向导，真实密钥不要写入仓库。

## 手动部署

需要 Node.js 22.19 或更新的 22.x、npm、Wrangler 和 Cloudflare 账号。项目脚本会在没有 Rust 的 Linux 构建机上安装 Rust；构建机需要能访问 Rust 与 npm 软件源。Windows 请在 WSL 中运行构建脚本。

```bash
npm ci
npx wrangler login
npx wrangler d1 create tagebot-db --update-config
```

先在 `wrangler.jsonc` 中填好 `vars.PUBLIC_URL`，再进行首次发布。首次部署会创建 Worker；发布后设置密钥、应用迁移并重新发布：

```bash
npm run build
npx wrangler deploy
npx wrangler secret put APP_SECRET
npm run db:migrate
npx wrangler deploy
```

后续升级使用：

```bash
npm run build
npm run deploy
```

`npm run deploy` 会先应用尚未执行的 D1 迁移，再部署 Worker。在 Cloudflare Workers Builds 中部署时，不需要手动运行这些命令；确认 Build 和 Deploy command 使用前述项目脚本即可。

## 部署范围与限制

- Cloudflare 版本使用 D1，不连接 Docker 版 PostgreSQL。切换平台不会自动迁移已有 SQLite 或 PostgreSQL 数据。
- D1 目前不支持项目中的积分、签到、发言积分等关键事务；依赖这些事务的红包、商城等业务不能用于生产账务。另请阅读主说明中的[运行范围](../README.md#运行范围)。
- Cloudflare Worker 暂不支持 AI 自动回复；使用该功能请部署 Docker 版。
- Telegram Webhook 必须使用公网 HTTPS 地址。配置 `PUBLIC_URL` 后，在后台重新设置 Webhook。
- 生产环境使用一个 Worker 连接对应的生产 D1 数据库。不要将测试或预览 Worker 连接到生产 D1。
- 发布数据库变更前确认目标 D1 账号和数据库。Wrangler 会记录已应用的迁移；不要手动删除或重命名已经应用的迁移文件。

## 常见问题

### `APP_SECRET is required` 或示例占位密钥错误

在 Worker 的 **Settings → Variables and Secrets** 中设置唯一的 Secret `APP_SECRET`，然后重新部署。

### D1 找不到数据库或提示缺少 `database_id`

一键部署应自动创建 D1，并将数据库 ID 写入副本仓库的 `wrangler.jsonc`。手动部署时先执行 `npx wrangler d1 create tagebot-db --update-config`，确认 `DB` 绑定已有正确 ID，再应用迁移并发布。

### 页面打开但 API 失败或提示缺少数据表

检查 Cloudflare Build 日志中的 `npm run build` 和 Deploy 日志中的 `npm run db:migrate`。Deploy command 应为 `npm run deploy`，Workers Builds 根目录应指向仓库根目录。

### `/panel` 或 Webhook 地址不正确

将 `wrangler.jsonc` 的 `vars.PUBLIC_URL` 改成当前 Worker 的 HTTPS Origin（仅域名，不带路径），提交后等待重新部署。

## Cloudflare 官方参考

- [Deploy to Cloudflare 按钮](https://developers.cloudflare.com/workers/platform/deploy-buttons/)
- [Workers Builds 配置](https://developers.cloudflare.com/workers/ci-cd/builds/configuration/)
- [Workers Builds 构建环境](https://developers.cloudflare.com/workers/ci-cd/builds/build-image/)
- [Rust Workers 构建](https://developers.cloudflare.com/workers/languages/rust/)
- [D1 数据库迁移](https://developers.cloudflare.com/d1/reference/migrations/)
