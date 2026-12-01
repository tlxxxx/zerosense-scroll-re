import { useEffect, useRef, type ReactNode } from "react";

export default function Modal({ label, onCancel, children }: { label: string; onCancel: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  return <dialog ref={ref} className="app-dialog" aria-label={label} onCancel={(event) => {
    event.preventDefault();
    onCancel();
  }}>{children}</dialog>;
}
