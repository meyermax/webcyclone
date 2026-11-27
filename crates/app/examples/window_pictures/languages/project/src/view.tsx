import { useState } from "react";

type Props = { title: string; items: string[] };

export function Список({ title, items }: Props) {
  const [open, setOpen] = useState(false);
  return (
    <section className="list" aria-label={title}>
      <h2 onClick={() => setOpen(!open)}>{title} 📋</h2>
      {open && items.map((item) => <p key={item}>{item}</p>)}
    </section>
  );
}
