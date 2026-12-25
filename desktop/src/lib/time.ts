export function formatRelativeTime(timestampMs: number, referenceMs: number): string {
  if (!timestampMs) return "—";
  const normalized = timestampMs < 1e12 ? timestampMs * 1000 : timestampMs;
  const seconds = Math.max(0, Math.floor((referenceMs - normalized) / 1000));
  if (seconds < 5) return "just now";
  if (seconds < 60) return `${seconds}s ago`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  return `${Math.floor(hours / 24)}d ago`;
}
