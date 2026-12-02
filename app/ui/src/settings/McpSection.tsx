import { S } from '@/lib/strings';
import { useApp } from '@/stores/app';
import { ErrorState, LoadingState } from '@/components/states/States';
import { CopyBlock } from './CopyBlock';
import { claudeCodeCommand, claudeDesktopConfig } from './mcpSnippet';

export function McpSection() {
  const info = useApp((s) => s.info);
  const error = useApp((s) => s.infoError);
  const loadInfo = useApp((s) => s.loadInfo);
  if (error) return <ErrorState title={S.settings.loadFailed} error={error} onRetry={() => void loadInfo()} className="py-4" />;
  if (!info) return <LoadingState className="py-4" />;
  return (
    <div className="flex flex-col gap-4">
      <p className="wd-text-body text-ink-muted">{S.settings.mcpDetail}</p>
      <div>
        <h3 className="field-label">{S.settings.claudeCode}</h3>
        <p className="wd-text-body mb-2 text-ink">{S.settings.claudeCodeDetail}</p>
        <CopyBlock label={S.settings.claudeCode} text={claudeCodeCommand(info.mcp, info.platform)} />
      </div>
      <div>
        <h3 className="field-label">{S.settings.claudeDesktop}</h3>
        <p className="wd-text-body mb-2 text-ink">{S.settings.claudeDesktopDetail}</p>
        <CopyBlock label={S.settings.claudeDesktop} text={claudeDesktopConfig(info.mcp)} />
      </div>
    </div>
  );
}
