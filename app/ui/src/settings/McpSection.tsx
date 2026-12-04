import { S } from '@/lib/strings';
import { useApp } from '@/stores/app';
import { ErrorState, LoadingState } from '@/components/states/States';
import { CopyBlock } from './CopyBlock';
import { argsLine, claudeCodeCommand, mcpServersConfig, vscodeConfig } from './mcpSnippet';

/** One app's setup: its name, where the snippet goes, and the snippet. */
function Client({ title, detail, text }: { title: string; detail: string; text: string }) {
  return (
    <div>
      <h3 className="field-label">{title}</h3>
      <p className="wd-text-body mb-2 text-ink">{detail}</p>
      <CopyBlock label={title} text={text} />
    </div>
  );
}

/** One value an app asks for on its own (the command, the arguments), named above its snippet. */
function Part({ label, text }: { label: string; text: string }) {
  return (
    <div>
      <p className="wd-text-caption mb-1 text-ink-muted">{label}</p>
      <CopyBlock label={label} text={text} />
    </div>
  );
}

/** How to connect an AI app to the MCP server (`workdesk --mcp`): Claude, Grok Build (Cursor), VS Code, then any other app. */
export function McpSection() {
  const info = useApp((s) => s.info);
  const error = useApp((s) => s.infoError);
  const loadInfo = useApp((s) => s.loadInfo);
  if (error) return <ErrorState title={S.settings.loadFailed} error={error} onRetry={() => void loadInfo()} className="py-4" />;
  if (!info) return <LoadingState className="py-4" />;
  return (
    <div className="flex flex-col gap-4">
      <p className="wd-text-body text-ink-muted">{S.settings.mcpDetail}</p>
      <Client title={S.settings.claudeCode} detail={S.settings.claudeCodeDetail} text={claudeCodeCommand(info.mcp, info.platform)} />
      <Client title={S.settings.claudeDesktop} detail={S.settings.claudeDesktopDetail} text={mcpServersConfig(info.mcp)} />
      <Client title={S.settings.cursor} detail={S.settings.cursorDetail} text={mcpServersConfig(info.mcp)} />
      <Client title={S.settings.vscode} detail={S.settings.vscodeDetail} text={vscodeConfig(info.mcp)} />
      <div>
        <h3 className="field-label">{S.settings.otherApps}</h3>
        <p className="wd-text-body mb-2 text-ink">{S.settings.otherAppsDetail}</p>
        <div className="flex flex-col gap-2">
          <Part label={S.settings.mcpCommand} text={info.mcp.command} />
          <Part label={S.settings.mcpArgs} text={argsLine(info.mcp, info.platform)} />
        </div>
      </div>
    </div>
  );
}
