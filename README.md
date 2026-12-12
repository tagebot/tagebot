# TegetBot

TegetBot 是面向 Telegram 群组和频道的运营管理平台，提供机器人接入、群管理、积分、商城和抽奖功能。项目使用 Rust 和 Vue 3，支持 Docker 部署，可使用 SQLite 或外部 PostgreSQL。

查看[更新记录](CHANGELOG.md)。

## 功能

- **机器人与群组**：超级管理员管理机器人，后台账号按群授权；同一机器人可以管理多个群，同群的多个机器人分别保存数据。
- **群管理**：入群验证、过滤与防刷屏、强制关注、举报、管理员命令和定时宵禁。
- **群运营**：签到、积分流水、等级与用户标签、发言权限、积分红包、邀请链接和广播。
- **商城与抽奖**：商品兑换、核销、活动条件和自定义报名口令。
- **AI 自动回复**：按群配置兼容 Chat Completions 的第三方接口、系统设定和请求间隔，明确 @机器人或回复机器人时触发。

## Cloudflare 一键部署

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https%3A%2F%2Fgithub.com%2Ftagebot%2Ftagebot)

Cloudflare 部署和升级步骤见[中文说明](docs/cloudflare-deployment.zh-CN.md)，以及 [English guide](docs/cloudflare-deployment.en.md)。Cloudflare 按钮会将公开仓库复制到您的 GitHub 账号，并为 Worker 配置 Workers Builds；构建流程会生成 Web 页面和 Rust/Wasm Worker，并在发布时应用 D1 数据库迁移。

## Docker 部署

需要 Docker、Docker Compose 和 Python 3。从项目目录准备配置：

```bash
cp .env.example .env
chmod 600 .env
openssl rand -hex 32
```

将生成的随机密钥填入 `.env` 的 `APP_SECRET`，并设置公网 HTTPS 地址 `PUBLIC_URL`。需要外部 PostgreSQL 时，设置 `DATABASE_URL`；否则使用 `./data` 中的 SQLite 数据库。

使用发布镜像启动或升级：

```bash
bash scripts/upgrade.sh
```

默认镜像为 `ghcr.io/tagebot/tagebot:edge`，也可在 `.env` 中配置其他标签，或在执行脚本时指定已发布的镜像版本。镜像不可公开拉取时，请先执行 `docker login ghcr.io`。需要从源码构建时，使用 `docker compose up -d --build`。

启动后访问 `http://服务器地址:8080`，初始化超级管理员，并在后台添加 Telegram 机器人。Webhook 模式要求 `PUBLIC_URL` 可从公网访问；也可在后台选择 Polling 模式。

后台登录默认在同一 IP 15 分钟内失败 5 次后封禁 30 分钟；失败 3 次后要求完成算术验证码。超级管理员可在全局系统配置中调整阈值、时长、验证码开关，并手动封禁或解封 IP。Telegram 私聊 `/admin` 提供的一次性登录链接默认有效 120 分钟；仍会核验该账号当前是对应群管理员，并遵守该群现有授权审批和账号两步验证设置。若 Docker 服务位于反向代理后，只有在代理会覆盖客户端提供的转发 IP 请求头时才设置 `TRUST_PROXY_HEADERS=true`；否则请保持默认值，以避免伪造来源地址。

### PostgreSQL

在 `.env` 中设置 PostgreSQL 连接字符串，账户需具备创建和迁移应用表的权限。建议启用 TLS 并通过 Compose 覆盖文件以只读方式挂载 CA 证书。URL 中的特殊字符需要编码。

将 `DATABASE_URL` 指向 PostgreSQL **不会自动迁移 SQLite 历史数据**。切换前应备份原数据库和 `APP_SECRET`，并单独迁移、核对数据。使用升级脚本备份 PostgreSQL 时，宿主机需要可连接数据库的兼容版本 `pg_dump`。

## 升级与备份

升级前保留数据库备份及原 `APP_SECRET`；密钥用于解密已保存的机器人 Token 和 AI 接口密钥。升级脚本会拉取镜像，停止旧容器、备份数据库、启动新容器并检查健康状态。备份保存在 `backups/`，升级期间会短暂中断服务。

镜像回退不会自动回退数据库。确认旧镜像与当前数据库结构兼容后，可执行 `bash scripts/upgrade.sh rollback --schema-compatible`。PostgreSQL 角色等集群级对象需要另行备份；其他程序同时写入数据库时，应自行协调停写。

当前请保持单个应用实例运行，避免轮询、定时任务和抽奖操作重复执行。健康检查仅表示服务存活，升级后还应检查后台、机器人接收状态和重要业务功能。

## 机器人与群组

1. 在后台添加机器人，将其加入目标群并授予所需管理权限。
2. 在机器人管理页面配置并检查 Webhook 或 Polling。若入群事件未被接收，可使用“按群/频道 ID 同步”补录已加入的群组。
3. 在顶部选择目标群组。超级管理员可在用户管理中向后台账号授予群组管理权限。
4. 群管理员先私聊机器人发送 `/start`，再发送 `/admin` 查看可管理的群。群内指令及其适用范围可在后台“群管与成员指令表”查看。

### Telegram 网页登录与群组授权

超级管理员可在“全局系统配置 → Telegram 网页登录与群级授权”选择登录机器人并开启 Telegram 登录。使用前，需在 BotFather 对该机器人执行 `/setdomain`，绑定后台站点的 HTTPS 域名。群管理员私聊对应机器人并发送 `/admin`，从具体群组行点击“网页管理”即可登录。

新群主的访问申请默认需要超级管理员审批。审批后只获得申请对应群组的管理权限；普通群管理员始终需要超级管理员明确授权。关闭“群主申请需超级管理员审批”后，只有 Telegram 当前确认的群主身份可以自动获得该群权限。已有用户名密码账号可先在“账号安全”中绑定 Telegram；绑定操作要求当前密码，启用 TOTP 时还需提供动态验证码。

群内管理员可回复成员消息发送 `加积分 50`、`扣积分 20` 或 `查积分`，也可使用 `/addpoints`、`/removepoints`、`/ban`、`/mute` 等命令。多机器人群建议使用 `@机器人用户名` 或 `/命令@机器人用户名` 指定机器人。成员处罚需要机器人具备相应 Telegram 权限。匿名管理员的操作结果在群内公开显示，积分调整回复约 30 秒后删除。Telegram 不提供匿名操作者个人身份及单项权限，匿名命令按群身份执行并记录，请谨慎授予管理员匿名发言权限。

可在后台配置宵禁指令、等级权限白名单、举报口令和抽奖报名口令。默认宵禁指令为“下课”开启、“上课”解除，需在群宵禁管理中启用。邀请链接由成员私聊机器人发送“邀请”获取。

强制关注功能需要填写目标群组或频道的 Telegram 数字 ID，并将执行机器人加入目标、设为管理员；可在后台检查机器人权限。

## AI 自动回复

在后台“系统与安全中心 → 群组 AI 自动回复”选择群组，配置服务地址、模型、密钥和系统设定，保存后可测试。密钥加密保存，不会在后台回显。服务商会收到系统设定和用户当前问题，请根据服务商的数据政策和计费规则使用。

系统设定会作为高优先级指令发送，但模型不能保证始终遵守或回答正确。AI 不执行群管理或积分操作。当前 Docker 版本支持 AI 接口调用；Cloudflare Worker 暂不支持该功能。

## 运行范围

- SQLite 和 PostgreSQL 支持主要积分业务。升级不会自动修复历史余额、流水或库存差异，重要数据请在备份副本上核对。
- 抽奖报名和扣分使用事务，但开奖、发奖及退款仍有流程限制；开展付费活动前请核对账务并做好备份。
- Cloudflare D1 的积分、签到、红包、商城及相关事务目前不可用；不要将 Worker 用于依赖这些业务的生产场景。
- Telegram 普通群命令可由机器人在约 30 秒后删除，需授予删消息权限。临时命令由 Telegram 客户端处理，无法保证在固定时间消失。

## 开发与测试

```bash
cargo test -p tagebot-core -p tagebot-server --locked
cd web
npm ci
npm test
npm run build
```

配置示例见 [.env.example](.env.example)。请勿将 `.env`、数据库、机器人 Token 或服务商密钥提交到仓库。
