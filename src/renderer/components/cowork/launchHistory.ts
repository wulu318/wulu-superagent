import { AgentId } from '@shared/agent';

import type { CoworkSessionSummary } from '../../types/cowork';

export function launchHistory(sessions: readonly CoworkSessionSummary[], currentAgentId: string) {
  if (!currentAgentId) return [];
  const top: CoworkSessionSummary[] = [];
  for (const session of sessions) {
    if ((session.agentId?.trim() || AgentId.Main) !== currentAgentId || !session.title?.trim()) continue;
    const at = top.findIndex(item => item.updatedAt < session.updatedAt);
    if (at !== -1) top.splice(at, 0, session);
    else if (top.length < 3) top.push(session);
    if (top.length > 3) top.pop();
  }
  return top;
}
