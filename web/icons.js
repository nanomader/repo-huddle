const paths = {
  panel: "M3 4H21V20H3ZM9 4V20",
  moon: "M20 14A9 9 0 0 1 10 4 8.5 8.5 0 1 0 20 14Z",
  sun: "M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0ZM12 2V4M12 20V22M2 12H4M20 12H22M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",
  plus: "M12 5V19M5 12H19",
  close: "M5 5L19 19M19 5L5 19",
  more: "M5 12h.5m6.25 0h.5m6.25 0h.5",
  folder: "M2 6Q2 4 4 4H9L12 7H20Q22 7 22 9V18Q22 20 20 20H4Q2 20 2 18ZM3 10H21",
  branch:
    "M6 3V15M8 17C17 17 18 13 18 9M9 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0M21 6a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
  github: "M9 21v-4c-4-1-6-3-5-8L4 5l4 1q4-2 8 0l4-1-1 4q2 7-5 8v4M3 16q2 4 6 3",
  gitlab: "M2 13l3-10 3 7h8l3-7 3 10-10 8ZM8 10l4 11 4-11",
  link: "M10 14l4-4M7 11l-2 2a4 4 0 0 0 6 6l3-3M10 8l3-3a4 4 0 0 1 6 6l-2 2",
  download: "M12 3V15M7 10L12 15 17 10M4 16V20H20V16",
  trash: "M3 6H21M9 6V3H15V6M6 6L7 21H17L18 6M10 10V17M14 10V17",
  refresh: "M20 9a8 8 0 1 0 0 7M20 4V10H14",
  cards: "M6 8H20V21H6ZM3 16V4H16M10 12H16M10 16H14",
  send: "M12 20V4M5 11L12 4 19 11",
  down: "M12 4V20M5 13L12 20 19 13",
  stop: "M6 6H18V18H6Z",
  command: "M4 6L10 12 4 18M12 18H20",
  read: "M5 3H14L19 8V21H5ZM14 3V8H19M9 12H15M9 16H13",
  edit: "M4 16L17 3 21 7 8 20 3 21ZM14 6L18 10",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0M15 15L21 21",
  web: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M3 12H21M12 3Q4 12 12 21Q20 12 12 3",
  copy: "M8 8H20V21H8ZM4 16V3H15",
  chat: "M3 4H21V17H10L5 21V17H3Z",
  arrow: "M6 18L18 6M8 6H18V16",
  chevron: "M6 9L12 15 18 9",
  map: "M3 4H9V10H3ZM15 14H21V20H15ZM9 7H18V14M6 10V17H15",
  chart: "M4 19V12M11 19V8M18 19V4",
  store: "M4 6C4 1 20 1 20 6S4 11 4 6V18C4 23 20 23 20 18V6M4 12C4 17 20 17 20 12",
  shield: "M12 2L20 6V12Q20 18 12 22Q4 18 4 12V6ZM9 12L11 14 16 9",
}
export function icon(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg")
  const path = document.createElementNS(svg.namespaceURI, "path")
  svg.setAttribute("viewBox", "0 0 24 24")
  svg.setAttribute("aria-hidden", "true")
  path.setAttribute("d", paths[name] || paths.command)
  svg.append(path)
  return svg
}
