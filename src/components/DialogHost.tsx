import { useEffect, useRef, useState, type FormEvent } from "react";

import { useT } from "@/i18n";
import { useUiStore, type DialogRequest } from "@/store/ui";

import { Modal } from "./Modal";
import { Button } from "./ui/Button";
import { TextInput } from "./ui/Field";

function PromptBody({ dialog }: { dialog: Extract<DialogRequest, { type: "prompt" }> }) {
  const t = useT();
  const close = useUiStore((s) => s.closeDialog);
  const [values, setValues] = useState(() => dialog.fields.map((f) => f.value ?? ""));
  const first = useRef<HTMLInputElement>(null);

  useEffect(() => {
    first.current?.focus();
    first.current?.select();
  }, []);

  const valid = dialog.fields.every((field, i) => !field.required || values[i].trim().length > 0);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!valid) return;
    useUiStore.setState({ dialog: null });
    dialog.resolve(values);
  };

  return (
    <form onSubmit={submit} className="p-6">
      <h2 className="font-display text-lg font-semibold text-fg">{dialog.title}</h2>
      <div className="mt-4 space-y-3">
        {dialog.fields.map((field, i) => (
          <label key={field.label} className="block">
            <span className="mb-1.5 block text-xs font-medium text-muted">{field.label}</span>
            <TextInput
              ref={i === 0 ? first : undefined}
              value={values[i]}
              placeholder={field.placeholder}
              spellCheck={false}
              onChange={(event) => setValues((v) => v.map((old, j) => (j === i ? event.target.value : old)))}
            />
          </label>
        ))}
      </div>
      <div className="mt-6 flex justify-end gap-2">
        <Button onClick={close}>{t("action.cancel")}</Button>
        <Button type="submit" variant="primary" disabled={!valid}>
          {dialog.confirm}
        </Button>
      </div>
    </form>
  );
}

function ConfirmBody({ dialog }: { dialog: Extract<DialogRequest, { type: "confirm" }> }) {
  const t = useT();
  const close = useUiStore((s) => s.closeDialog);
  const accept = () => {
    useUiStore.setState({ dialog: null });
    dialog.resolve(true);
  };
  return (
    <div className="p-6">
      <h2 className="font-display text-lg font-semibold text-fg">{dialog.title}</h2>
      <p className="mt-2 text-sm leading-relaxed text-muted">{dialog.body}</p>
      <div className="mt-6 flex justify-end gap-2">
        <Button onClick={close}>{t("action.cancel")}</Button>
        <Button variant={dialog.danger ? "danger" : "primary"} onClick={accept} autoFocus>
          {dialog.confirm}
        </Button>
      </div>
    </div>
  );
}

export function DialogHost() {
  const dialog = useUiStore((s) => s.dialog);
  const close = useUiStore((s) => s.closeDialog);
  return (
    <Modal open={!!dialog} onClose={close} label={dialog?.title}>
      {dialog?.type === "prompt" && <PromptBody key={dialog.title} dialog={dialog} />}
      {dialog?.type === "confirm" && <ConfirmBody dialog={dialog} />}
    </Modal>
  );
}
