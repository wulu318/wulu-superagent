import { AgentId } from '@shared/agent';
import { expect, test } from 'vitest';

import type { CoworkSessionSummary } from '../../types/cowork';
import { launchHistory } from './launchHistory';

const task = (id: string, updatedAt: number, agentId?: string) => ({
  id, updatedAt, agentId, title: id, pinned: false, createdAt: 1, status: 'running',
} as CoworkSessionSummary);
test('keeps history agent-scoped, including legacy main records', () => {
  const rows = [task('private', 50, 'second'), task('legacy', 1), task(' ', 99)];
  expect(launchHistory(rows, AgentId.Main).map(row => row.id)).toEqual(['legacy']);
  expect(launchHistory(rows, 'second').map(row => row.id)).toEqual(['private']);
  expect(launchHistory(rows, '')).toEqual([]);
});
test('stable top three without reordering pinned sidebar records', () => {
  const rows = [task('old', 1),task('a', 8),task('b', 8),task('c', 12),task('d', 7)];
  const before = rows.slice();
  expect(launchHistory(rows, AgentId.Main).map(row => row.id)).toEqual(['c','a','b']);
  expect(rows).toEqual(before);
});
