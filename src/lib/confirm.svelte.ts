export type ConfirmOptions = {
  title?: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
};

export type ActiveConfirm = ConfirmOptions & {
  resolve: (accepted: boolean) => void;
};

export const confirmState = $state<{ current: ActiveConfirm | null }>({ current: null });

export function confirmAction(opts: ConfirmOptions): Promise<boolean> {
  if (confirmState.current) {
    confirmState.current.resolve(false);
    confirmState.current = null;
  }
  return new Promise<boolean>((resolve) => {
    confirmState.current = {
      ...opts,
      resolve,
    };
  });
}

export function settleConfirm(accepted: boolean): void {
  const cur = confirmState.current;
  if (!cur) return;
  confirmState.current = null;
  cur.resolve(accepted);
}
