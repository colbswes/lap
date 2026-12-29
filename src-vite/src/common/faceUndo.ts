import { emit as tauriEmit } from '@tauri-apps/api/event';
import { undoLastFaceAction } from '@/common/api';
import { PERSONS_CHANGED_EVENT } from '@/common/personContext';
import { useToast } from '@/common/toast';

type TranslateFn = (key: string, params?: Record<string, unknown>) => string;

let undoInFlight = false;

/**
 * Undo the most recent face/person change on the backend and broadcast a
 * PERSONS_CHANGED_EVENT so the People sidebar, photo grid, info panel, and
 * image viewer all refresh immediately.
 */
export async function performFaceUndo(
  t: TranslateFn,
  options: { undoId?: number | null; silentWhenEmpty?: boolean } = {},
): Promise<boolean> {
  if (undoInFlight) return false;
  undoInFlight = true;
  const toast = useToast();
  try {
    const result = await undoLastFaceAction(options.undoId ?? null);
    if (!result) {
      if (!options.silentWhenEmpty) {
        toast.info(t('menu.person.undo_nothing'));
      }
      return false;
    }
    void tauriEmit(PERSONS_CHANGED_EVENT, {
      undo: true,
      personIds: result.affected_person_ids || [],
      fileIds: result.affected_file_ids || [],
    });
    toast.info(t('menu.person.undone'));
    return true;
  } catch (error) {
    console.error('Failed to undo face action:', error);
    toast.error(t('menu.person.undo_failed'));
    return false;
  } finally {
    undoInFlight = false;
  }
}

/**
 * Show a success toast with an inline Undo action button for a face/person edit.
 */
export function showFaceUndoToast(
  t: TranslateFn,
  message: string,
  undoId?: number | null,
): number {
  const toast = useToast();
  return toast.success(message, {
    duration: 7000,
    action: {
      label: t('menu.person.undo'),
      onClick: () => performFaceUndo(t, { undoId: undoId ?? null }),
    },
  });
}
