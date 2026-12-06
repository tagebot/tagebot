# ⚡ TeleOps — Telegram 社群运营与多机器人管理平台

基于 **Rust（Axum + SQLite WAL / PostgreSQL / Cloudflare D1 WASM）+ Vue 3（TypeScript + Tailwind CSS + Naive UI）** 构建的 Telegram 社群运营与群管机器人，支持 **Docker 单容器自托管** 与 **Cloudflare Workers / Pages Serverless 双端部署**。

---

## ✨ 全量核心功能（Phase 1 → Phase 4 已完结）

- **🤖 多机器人 & 多租户 RBAC**：
  - 超级管理员（`super_admin`）：全局配置中心、新群默认模板、租户机器人配额管理、多用户管理与操作审计日志。
  - 机器人管理员（`tenant_admin`）：严格数据隔离，仅管理本人名下机器人及对应群组/商城/抽奖。
  - Token 采用 AES-256-GCM 加密存储，后台支持 PBKDF2-SHA256、JWT 与 **TOTP 两步验证（2FA）**。
- **⚡ 8 级消息处理中间件流水线 & M1–M3 风控**：
  - M1-01/02/03/04/05：Anti-Raid 防炸群降级、入群昵称过滤（无用户名/含链接/黑名单/正则）、算术/Emoji/按钮入群验证、欢迎消息定时自毁。
  - M2-01/02/05/06/12：有效发言判定、`/report` & `@admin` 群聊举报（达阈值自动删消息 + 管理群推送）、发言强制关注频道/群组、语言白名单、高频/超长文防刷屏。
  - M3 规则引擎：外链/转发锁、关键词与正则过滤、阶梯警告处罚（Warn → Mute → Ban）、关键词自动回复（精准/包含/前缀/正则 + 自毁时间）。
- **📅 21 项全自定义签到系统**：
  - 支持开启/关闭、过滤自动发送签到、自定义指令与自动删除时间、签到成功/重复提示模板 + 按钮列表 + 实时预览。
  - 连续签到分页排行榜（自定义头部/行模板/空状态/未知成员文案）、可视化签到日历与本月漏签补签闭环（`checkin_records`）。
- **🔥 互动生态与积分商城（M2 & M4）**：
  - **M4-05 积分红包 🧧**：`/hb <总分> <份数> [equal|口令]`，二倍均值拼手气、原子防超领、手气最佳、24h 过期自动退回。
  - **M2-07 天降随机宝箱 🎟**、**M2-08 连续发言火花（3/7/30天里程碑）**、**M2-10 聊天积分消耗**、关键词晒单/打卡积分。
  - **M4-07 群友积分继承**（支持手续费比例与强审计）与 **M4-08 积分商城 & 虚拟卡密池（`mall_cdkeys` 自动出库私发 / `EW-XXXXXXXX` 核销码）**。
- **🔗 邀请链接与 M5 命令体系（M5 & M6）**：
  - 原生 `createChatInviteLink` 专属追踪链接（`/invite`、`/invitetop`）、`chat_join_request` 入群审批卡片、后台 CSV 导出。
  - `/ban` / `/dban` / `/mute` 人类时长解析（`10m`/`2h`/`7d`）、`/unwarn`、`/resetwarn`、`/info`、`/settings`。
- **🎁 7 大玩法 & 8 重条件抽奖系统（M7）**：
  - 28 项群组抽奖模板与实时预览、查询指令 `抽奖`、消息/结果置顶、静默黑名单、创建后动态追加多奖品。
  - 7 种玩法（基础 / 积分 / 乐透 / 发言次数 / 任务 / 发言排行榜 / 邀请排行榜）+ 8 重参与门槛（频道/群组关注、入群天数、发言数、签到数、邀请数、最低积分、必须设置用户名、禁止管理员参与）。
  - 防重入开奖锁 + 开奖瞬间二次复检（退群/取关自动递补）+ **开奖赞助商中奖兑换码私信核销闭环**（`/mywins` + `/verifywin`）。

---

## 🤖 Telegram 内管理群组

1. 将机器人添加到群并授予所需的管理员权限。管理员先私聊机器人发送 `/start`，再发送 `/admin`（或 `/manage`）查看自己有权管理的群。修改入群验证、外链、转发和签到开关需要群主或拥有更改群资料权限的管理员；每次操作都会重新校验当前权限。
2. 在群内回复成员消息发送 `/addpoints 50`、`/removepoints 20`、`/ban`、`/mute 10m` 等指令；也可使用 `/addpoints 用户ID 50`。多机器人群可使用 `/ban@机器人用户名`、`@机器人用户名 ban` 或 `@机器人用户名 加积分 50` 指定机器人。
3. 封禁、禁言等操作要求操作者及机器人具备相应管理权限。匿名管理员请切换为个人身份，频道或匿名消息不能作为成员操作目标。普通 `@机器人用户名 ban` 消息能否被机器人收到还取决于机器人在群中的权限和隐私模式；详见 [Telegram Bot 隐私模式](https://core.telegram.org/bots/features#privacy-mode)。

已有机器人升级后可在后台机器人管理页执行“同步指令”，让 Telegram 客户端的命令菜单显示 `/admin`；即使尚未同步，直接手动输入命令也可使用。

### 入群后未显示群组

Telegram 会通过机器人自身的 `my_chat_member` 更新通知入群；如果机器人不在线、接收方式未配置或更新已过期，Telegram 不提供按机器人列出所有群组的接口。请确认机器人在后台处于启用状态：Webhook 模式须注册可从公网访问的 HTTPS 地址；Polling 模式与 Webhook 互斥，启用或切换到 Polling 时会先删除已有 Webhook，保留 Telegram 尚未投递的更新。旧版已启用的 Polling 机器人可在后台停用后重新启用以重新配置接收方式。

如果入群更新已经丢失，在机器人管理页选择“按群 ID 同步”，输入已加入群的 Telegram 数字 ID。服务会调用 Telegram 核对该机器人确实属于对应群组，再创建或恢复群记录；此操作不会列举未知群，也不会自动修复接收通道配置。重新加入群组会保留该群已有设置。普通群升级为超级群时会保留内部群记录和积分；已有同目标 ID 的独立群记录会拒绝自动合并，需人工核查。升级前群内正在进行的抽奖、红包和验证涉及旧消息 ID，需单独核查，不能假设自动迁移。

在机器人管理页可编辑备注、更新 Token 和切换接收模式；“设置 Webhook”使用 Telegram 可访问的公网 HTTPS 基础地址，支持端口 443、80、88 和 8443。注册后可用“检查接收状态”查询 Telegram 的 Webhook 配置、待投递数量和最近错误；Polling 模式下配置一致不代表轮询进程在线。旧记录未同步用户名时可点击“同步机器人身份”。普通文字“签到”要求机器人能收到群消息；隐私模式下可使用 `/checkin@机器人用户名`，或者将机器人设为群管理员。签到积分提交后若回复失败会记录错误，避免将不确定的网络发送结果重复提交。

删除机器人后，其历史群组不会继续出现在群组选择和工作台统计中，底层群组、成员和积分流水仍予以保留。重新添加同一 Telegram 机器人会产生新的内部记录，历史记录不会自动关联；如需恢复，须单独核对并迁移。

## 🐳 Docker 镜像部署与升级

GitHub Actions 会在测试通过后构建并发布 `ghcr.io/tagebot/tagebot` 的 `linux/amd64` 镜像。默认分支提交发布 `edge` 和 `sha-<完整提交>`；稳定版本标签 `v1.2.3` 发布 `1.2.3` 与 `latest`。预发布版本不会更新 `latest`；要锁定确切镜像，可使用发布任务摘要中的 digest。

首次安装时，在部署目录准备 `docker-compose.image.yml`、`scripts/upgrade.sh` 和 `scripts/upgrade_database.py`，复制 `.env.example` 为 `.env` 并配置 `APP_SECRET`、`TELEOPS_IMAGE` 和数据库连接。默认镜像为 `ghcr.io/tagebot/tagebot:edge`；私有 GHCR 包须先在部署机执行 `docker login ghcr.io`。首次发布后也需要确认包的可见性和服务器的拉取权限。服务器需要 Docker Compose、Python 3；外部 PostgreSQL 备份还需要能从宿主机连接数据库的兼容版本 `pg_dump`。

```bash
# 从部署目录执行：下载镜像并启动；后续同一命令更新当前指定标签
bash scripts/upgrade.sh

# 升级到指定版本或摘要（替换为实际已发布的引用）
bash scripts/upgrade.sh ghcr.io/tagebot/tagebot:1.2.3
```

升级脚本会先拉取新镜像，停止旧容器，并在 `backups/` 创建 SQLite 一致性快照或 PostgreSQL 数据库备份，再启动新容器并检查健康状态；失败时停止新容器并保留备份和旧镜像 ID，不自动还原数据库。脚本要求数据库连接和 `APP_SECRET` 与旧容器一致。定时任务和机器人轮询暂不支持多实例，升级时会有短暂维护窗口；健康状态只表示进程存活，还应检查后台与机器人功能。PostgreSQL 备份不包含数据库角色等集群级对象，须另行备份；若有其他客户端写入数据库，仍需独立协调停写和恢复。

升级失败后，确认旧版本兼容当前数据库结构并检查备份，再使用 `bash scripts/upgrade.sh rollback --schema-compatible` 切换到上一个本机镜像。数据库迁移可能不可逆，镜像回退不会自动回退数据库，也不会自动恢复备份。额外的 Compose 配置（例如 PostgreSQL CA 证书挂载）放入 `docker-compose.override.yml`，或通过 `TELEOPS_COMPOSE_OVERRIDE` 指定。

### 从源码构建

```bash
# 首次部署：复制配置，将生成的密钥写入 .env 的 APP_SECRET
cp .env.example .env
chmod 600 .env
openssl rand -hex 32
# 使用编辑器将上面生成的密钥填入 .env，随后启动
docker compose up -d --build
# 访问 http://<服务器IP>:8080 初始化超级管理员
```

现有部署请将原有 `APP_SECRET` 写入 `.env`，不要生成新密钥；也可以像以前一样通过环境变量传入。`PUBLIC_URL` 配置公网访问地址，`TELEOPS_PORT` 配置宿主机端口，`TELEOPS_BIND_ADDRESS` 配置监听地址（使用反向代理时可设为 `127.0.0.1`）。SQLite 文件仍保存在原有 `./data` 目录，重建容器不会删除此目录。

常用维护命令：`docker compose ps` 查看状态，`docker compose logs -f teleops` 查看日志，`docker compose up -d --build` 构建并更新服务。升级前请备份数据库和原密钥，并先在备份副本上验证迁移。`.env` 不应提交到代码仓库或共享给他人。

### 外部 PostgreSQL

默认仍使用 SQLite。连接外部 PostgreSQL 时，在 `.env` 设置 `DATABASE_URL`，例如 `DATABASE_URL='postgresql://用户名:密码@数据库主机:5432/数据库名?sslmode=verify-full&sslrootcert=/run/secrets/postgres-ca.crt'`。请使用实际地址和证书，URL 中用户名或密码的特殊字符需要按 URL 规则编码。数据库账户需要拥有在目标数据库中创建和迁移应用表的权限，启动时会执行 PostgreSQL 迁移。

TLS 根证书需通过 Compose 挂载到容器，例如创建 `docker-compose.override.yml`，在 `teleops` 服务的 `volumes` 下添加 `- /服务器上的/ca.crt:/run/secrets/postgres-ca.crt:ro`。使用可信证书及与证书匹配的数据库主机名；不要将证书或密码放入镜像。隔离环境已验证核心事务与 Docker 启动，外部服务器的网络、证书及历史数据仍须在实际环境中验收。当前仅支持单个应用实例：不要同时启动多个应用容器处理同一组机器人，避免轮询和定时任务重复执行。将 `DATABASE_URL` 改为 PostgreSQL 不会自动迁移 SQLite 中的历史数据；切换前应保留 SQLite 数据和 `APP_SECRET` 并另行安排数据迁移和验证。

`APP_SECRET` 用于解密已保存的机器人 Token。升级现有部署时必须显式配置原来的密钥；如果先前依赖默认值，须先从旧部署配置或旧版本确认实际使用的值。直接生成新密钥会导致旧 Token 无法解密并使原会话失效。密钥轮换应先完成备份、重新加密迁移及恢复演练；本版本不会自动轮换密钥。请勿把密钥提交到代码仓库。

仅供从旧版本的默认配置恢复：旧 Compose、旧 Docker 直接启动、旧 Worker 各自使用的默认值分别是 `teleops-change-me-32-bytes-secret-key!`、`change-this-default-secret-in-production-32bytes!`、`teleops-cf-default-secret-please-change!`。若部署当时显式配置过密钥，应使用实际配置的值。这些旧默认值公开且不安全，使用它们恢复后应安排安全的密钥轮换。

安全升级后，旧版本签发的后台登录令牌将失效，所有管理员需要重新登录；绑定、关闭 2FA 及修改密码会要求重新验证账户信息。

### 积分账务升级说明

- SQLite 启动时会应用 `0006`–`0008` 迁移。升级已有数据库前请先制作可恢复的 SQLite 一致性备份，并在副本上演练升级；迁移不会自动修复历史余额、流水或库存差异。
- 积分继承 API 必须提供稳定的 `request_id`；对于超时或不确定结果的同一次请求，客户端必须复用相同 ID。后台页面在同一浏览器和账户保留待确认请求 ID；跨设备或清除浏览器数据后仍需人工核对再操作。
- 商城卡密池为空时沿用人工核销码回退；私信无法送达时，用户可与机器人私聊并使用 `/myredemptions` 查回自己的兑换凭证。
- Cloudflare D1 的积分变更、签到、发言计数和奖励、红包、商城及积分继承事务仍处于安全关闭状态；暂勿将本次账务升级部署到 Worker。相关 D1 运行时事务测试及实现尚未完成。
- 付费抽奖的参与、开奖和退款尚未纳入本次事务改造；启用前应先完成独立的状态机与重放保护验证。
- 通用积分变更的余额与流水在同一事务提交，但部分调用方尚未提供稳定的业务事件 ID；消息重放可能触发这些调用方重复奖励或扣费，不能视为全平台恰好执行一次。

## ☁️ Cloudflare Workers + Static Assets + D1 部署

```bash
cd web && npm install && npm run build && cd ..
npx wrangler d1 create teleops-db
# 执行全部统一 SQL 迁移文件
for f in migrations/*.sql; do npx wrangler d1 execute teleops-db --remote --file="$f"; done
npx wrangler secret put APP_SECRET
npx wrangler deploy
```
