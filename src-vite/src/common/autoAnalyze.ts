import { invoke } from '@tauri-apps/api/core';
import { config } from '@/common/config';
import { getRawDisplayOptions } from '@/common/rawDisplay';

/// Asks the backend to run every per-item pipeline (thumbnails, search
/// embeddings, faces and pets, video scan) on items that haven't had it.
/// Requests coalesce and the backend waits a couple seconds for more additions,
/// so calling this often is cheap.
export function requestAutoAnalyze() {
  const face = config.settings?.face;
  const thresholds = config.faceClusterThresholds ?? [0.50, 0.55, 0.65, 0.70];
  const clusterEpsilon = thresholds[face?.clusterThresholdIndex ?? 2] ?? 0.65;
  const thumbnailSize = Number(config.settings?.thumbnailSize || 512);
  invoke('auto_analyze', {
    faces: face?.enabled !== false,
    clusterEpsilon,
    thumbnailSize,
    rawDisplayOptions: getRawDisplayOptions(),
  }).catch(error => console.error('Auto analysis request failed:', error));
}
