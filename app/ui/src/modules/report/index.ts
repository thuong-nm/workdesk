import { S } from '@/lib/strings';
import type { ModuleDef } from '../types';
import { ReportModule } from './ReportModule';
import { useReport } from './store';

export const reportModule: ModuleDef = {
  id: 'report',
  get name() {
    return S.report.title;
  },
  icon: 'report',
  Component: ReportModule,
  onDataChanged: () => void useReport.getState().reload(),
  onProfileChanged: () => useReport.getState().resetForProfile(),
};
