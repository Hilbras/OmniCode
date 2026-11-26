# 计算机控制

> **状态：** 实验性 · **最后审阅：** 2026-11-26 · **读者：** 平台与工具开发者  
> 英文文档是事实来源。请从[手册索引](../index.md)开始；另见[功能清单](../../../FEATURES.md)与[路线图](../../../ROADMAP.md)。

计算机控制让模型在用户机器上截图并操作窗口、鼠标和键盘。它默认关闭，必须显式
开启实验开关；它属于高权限能力，不应当被当作普通文件工具。

## 分层

```text
ComputerScreenshot / Click / Type / Key / Application  (Tools)
        │
ComputerUseService                                      (engine feature)
        │
ComputerBackend                                         (platform seam)
        │
Ubuntu/X11 adapter -> xdotool / ImageMagick / X11
```

模型永远不直接调用操作系统 API。所有平台差异都在 `ComputerBackend` 后面；
新增 macOS 或 Windows 适配器不需要改工具或提示。

## 关键文件

| 文件 | 作用 |
|---|---|
| `packages/engine/src/features/computerUse/ubuntuBackend.ts` | X11 绑定、几何/显示器/窗口解析、按键规范化。 |
| `computerUseFeature.ts` | 实验开关控制的特性注册。 |
| `flag.ts` | `OMNICODE_EXPERIMENTAL_COMPUTER_USE`。 |

## 安全与观察策略

- 截图通过现有媒体路径进入模型，受图片大小、压缩和模型视觉能力限制。
- 点击、输入、按键需要审批；读取屏幕与输入操作分开授权。
- 截图区域、窗口列表和操作日志必须避免泄露凭据与隐私内容。
- 失败时返回明确错误，不静默降级到其他输入方式。

## 平台限制

当前适配器面向 Ubuntu/X11。Wayland 下截图与输入注入受合成器限制；没有可用的
X11 兼容层时会返回环境错误，而不是假装成功。macOS/Windows 尚未提供后端。

## 启用

```bash
OMNICODE_EXPERIMENTAL_COMPUTER_USE=1 omnicode
```

启用前确认：这是在受信任的本地会话中运行，屏幕上没有不该被模型看到的秘密。

---

**相关：**[手册索引](../index.md) · [功能清单](../../../FEATURES.md) · [路线图](../../../ROADMAP.md) · [仓库](https://github.com/Hilbras/OmniCode)
