export function Кнопка({ label, onPress }) {
  return (
    <button type="button" className="primary" onClick={onPress}>
      {label} ✨
    </button>
  );
}
