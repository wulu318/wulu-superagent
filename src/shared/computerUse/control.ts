export const phases = ['observe', 'confirm', 'verify', 'paused', 'manual', 'done', 'stopped', 'unverified'] as const;
export type ControlPhase = typeof phases[number];
export type ControlIntent = 'pause' | 'resume' | 'stop' | 'approve' | 'takeover';
export type ControlView = { id: string; seq: number; phase: ControlPhase };
export const finished = (phase: ControlPhase) =>
  phase === 'done' || phase === 'stopped' || phase === 'unverified';
