<script lang="ts">
  // Field Kit icons: 24px grid, square caps, no fill.
  const paths: Record<string, string> = {
    plus: 'M12 5v14M5 12h14',
    menu: 'M4 6h16M4 12h16M4 18h16',
    more: 'M12 6h.01M12 12h.01M12 18h.01',
    edit: 'M4 20h4L19 9l-4-4L4 16v4zM14 6l4 4',
    trash: 'M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3',
    send: 'M4 12h15M13 6l6 6-6 6',
    'arrow-right': 'M4 12h15M13 6l6 6-6 6',
    stop: 'M7 7h10v10H7z',
    refresh: 'M20 11a8 8 0 1 0-2.3 5.7M20 5v6h-6',
    close: 'M6 6l12 12M18 6L6 18',
    shield: 'M12 3l7 3v5c0 5-3 8.5-7 10-4-1.5-7-5-7-10V6l7-3zM9 12l2 2 4-4',
    book: 'M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2V5zM4 19a2 2 0 0 1 2-2h13',
    search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4',
    copy: 'M9 9h10v11H9zM5 15V4h10',
    external: 'M14 4h6v6M20 4l-9 9M18 14v6H4V6h6',
    power: 'M12 3v9M6.3 6.3a8 8 0 1 0 11.4 0',
    back: 'M15 5l-7 7 7 7',
    file: 'M6 3h8l4 4v14H6zM14 3v4h4',
    lock: 'M6 11h12v10H6zM8 11V8a4 4 0 0 1 8 0v3',
    upload: 'M12 16V4M7 9l5-5 5 5M4 20h16',
    chat: 'M4 5h16v11H9l-5 4V5z',
    alert: 'M12 3l10 18H2L12 3zM12 10v5M12 18h.01',
    map: 'M9 4L3 6v14l6-2 6 2 6-2V4l-6 2-6-2zM9 4v14M15 6v14',
    image: 'M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 5M15 9h.01',
    camera: 'M4 8h4l2-3h4l2 3h4v11H4zM12 11a3 3 0 1 0 0 6 3 3 0 0 0 0-6z',
    mic: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3',
  };
  let { name, size = 20, label }: { name: string; size?: number; label?: string } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="square"
  stroke-linejoin="miter"
  aria-hidden={label ? undefined : 'true'}
  role={label ? 'img' : undefined}
  aria-label={label}
  focusable="false"
>
  <path d={paths[name] ?? ''} />
</svg>
