/** Starting points of the mock backend, chosen with `?scenario=` in the URL. */
export const SCENARIOS = [
  'onboarding',
  'disconnected',
  'connecting',
  'connected',
  'conflict',
  'service',
  'error',
] as const;

export type Scenario = (typeof SCENARIOS)[number];
