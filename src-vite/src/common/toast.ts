import { MAX_TOASTS_PER_PLACEMENT } from '@/common/constants';
import { reactive } from 'vue';

export type ToastType = 'info' | 'success' | 'warning' | 'error';
export type ToastPlacement = 'bottom-right' | 'center';

export interface ToastAction {
  label: string;
  onClick: () => void | Promise<void>;
}

export interface ToastOptions {
  message: string;
  type?: ToastType;
  placement?: ToastPlacement;
  duration?: number;
  action?: ToastAction;
}

export interface ToastItem {
  id: number;
  message: string;
  type: ToastType;
  placement: ToastPlacement;
  duration: number;
  action?: ToastAction;
}

const DEFAULT_DURATION: Record<ToastType, number> = {
  info: 1200,
  success: 1600,
  warning: 2400,
  error: 3000,
};

const ACTION_TOAST_MIN_DURATION = 6000;

const items = reactive<ToastItem[]>([]);
const timers = new Map<number, ReturnType<typeof setTimeout>>();
const remainingById = new Map<number, number>();
const startedAtById = new Map<number, number>();
let nextToastId = 1;

function clearToastTimer(id: number) {
  const timer = timers.get(id);
  if (timer !== undefined) {
    window.clearTimeout(timer);
    timers.delete(id);
  }
}

function scheduleToastDismiss(id: number, delay: number) {
  clearToastTimer(id);
  startedAtById.set(id, Date.now());
  remainingById.set(id, delay);
  const timer = window.setTimeout(() => {
    removeToast(id);
  }, delay);
  timers.set(id, timer);
}

function pauseToast(id: number) {
  const startedAt = startedAtById.get(id);
  const remaining = remainingById.get(id);
  if (startedAt === undefined || remaining === undefined) return;
  clearToastTimer(id);
  const elapsed = Date.now() - startedAt;
  remainingById.set(id, Math.max(800, remaining - elapsed));
  startedAtById.delete(id);
}

function resumeToast(id: number) {
  if (!items.some((item) => item.id === id)) return;
  const remaining = remainingById.get(id);
  if (remaining === undefined) return;
  scheduleToastDismiss(id, remaining);
}

function removeToast(id: number) {
  clearToastTimer(id);
  remainingById.delete(id);
  startedAtById.delete(id);
  const index = items.findIndex((item) => item.id === id);
  if (index !== -1) {
    items.splice(index, 1);
  }
}

function showToast(options: ToastOptions) {
  const message = options.message?.trim();
  if (!message) return 0;

  const type = options.type ?? 'info';
  const placement = options.placement ?? 'bottom-right';
  const baseDuration = options.duration ?? DEFAULT_DURATION[type];
  const duration = options.action ? Math.max(baseDuration, ACTION_TOAST_MIN_DURATION) : baseDuration;
  const id = nextToastId++;

  const samePlacementItems = items.filter((item) => item.placement === placement);
  if (samePlacementItems.length >= MAX_TOASTS_PER_PLACEMENT) {
    removeToast(samePlacementItems[0].id);
  }

  items.push({
    id,
    message,
    type,
    placement,
    duration,
    action: options.action,
  });

  scheduleToastDismiss(id, duration);

  return id;
}

export function useToast() {
  return {
    items,
    showToast,
    removeToast,
    pauseToast,
    resumeToast,
    info(message: string, options: Omit<ToastOptions, 'message' | 'type'> = {}) {
      return showToast({ ...options, message, type: 'info' });
    },
    success(message: string, options: Omit<ToastOptions, 'message' | 'type'> = {}) {
      return showToast({ ...options, message, type: 'success' });
    },
    warning(message: string, options: Omit<ToastOptions, 'message' | 'type'> = {}) {
      return showToast({ ...options, message, type: 'warning' });
    },
    error(message: string, options: Omit<ToastOptions, 'message' | 'type'> = {}) {
      return showToast({ ...options, message, type: 'error' });
    },
  };
}
