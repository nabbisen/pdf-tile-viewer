# Keyboard Shortcuts

Shortcuts fire when the viewer has keyboard focus (click the tile grid area
first; the viewer is focused when a document opens). They never fire while a text
field has focus (search, jump to page, columns, password): typing `z`, `0`, `-`,
`+` or `=` there only types the character. While the zoom overlay or a dialog is
open, only that layer reacts to keys; nothing reaches the tile grid underneath.

## Tile grid

| Key | Action |
|-----|--------|
| `Z` | Toggle zen mode |
| `+` or `=` | Scale up 0.2 step |
| `-` | Scale down 0.2 step |
| `0` | Reset the scale to the default (1.0) |
| `Ctrl + Scroll` | Scale tile grid up / down |

## Page grid

Each page of the grid is a button, and the grid has **one** tab stop: `Tab` from the toolbar puts the focus on the page you
used last (or the first page in view), and `Tab` again leaves the grid. With a page focused, these keys move the focus from
page to page (the grid scrolls to keep it in view); they replace the scrolling keys of the next section for as long as a page has the focus.

| Key | Action |
|-----|--------|
| `Tab` | Into the grid (one stop), and out of it |
| `←` / `→` | Previous / next page |
| `↑` / `↓` | The page one row up / down, in the same column (the last tile of a shorter last row) |
| `PageUp` / `PageDown` | The page about one window height up / down, in the same column |
| `Home` / `End` | First / last page |
| `Enter` / `Space` | Open the page in the zoom view |

The keys stop at the first and last page; nothing wraps around. If you scroll with the mouse wheel away from the focused page, the
next arrow key moves from the first page in view, so the view does not jump back. Closing the zoom view returns the focus to the
page it was opened from. `Z`, `+`, `-`, `0` and `Escape` work as before.

## Scrolling

These keys scroll the tile grid, with the viewer, the toolbar or a panel focused (the search and outline
panels are described below). They work in zen mode too.

| Key | Action |
|-----|--------|
| `PageDown` / `PageUp` | Scroll down / up by one window height, minus a tenth that stays in view |
| `Home` / `End` | Scroll to the very top / bottom |
| `↓` / `↑` | Scroll down / up by 80 pixels |
| `→` / `←` | Scroll right / left by 80 pixels (only when the grid is wider than the window) |

The keys with `Ctrl`, `Alt` or `Cmd` held are left to the system. In the outline panel the arrow, `Home`, `End`,
`PageUp` and `PageDown` keys stay with the panel and do not scroll the grid. In the search panel, outside the
search field, they scroll the grid.

## Search results

| Key | Action |
|-----|--------|
| `F3` | Go to the next search match |
| `Shift + F3` | Go to the previous search match |

These work with a finished search (they do nothing without results) in the tile grid, the toolbar, the search panel
(also from inside its field) and the outline panel. They open the search panel if it was closed, so the position is shown.
They do nothing in zen mode, in the zoom overlay and in dialogs. In the search field, `Enter` goes to the next match
and `Shift + Enter` to the previous one when the word is unchanged since the search (otherwise `Enter` searches again);
see [Searching Text](../new-users/search.md).

## Zoom overlay

| Key | Action |
|-----|--------|
| `←` / `PageUp` | Previous page |
| `→` / `PageDown` | Next page |
| `Home` | First page |
| `End` | Last page |
| `+` / `=` | Increase overlay zoom scale |
| `-` | Decrease overlay zoom scale |

`Tab` and `Shift + Tab` move between the overlay's controls and stay inside the
overlay. Closing it returns the focus to the page it was opened from (or to the viewer if that page is gone).

## Escape closes one layer

One press of `Escape` closes exactly one layer, the top-most one, and never also
leaves the document. The layers, from the top:

| Open layer | `Escape` does |
|------------|---------------|
| External-link dialog or password prompt | Closes it (the zoom overlay or the dashboard stays) |
| Zoom overlay | Closes it |
| Search panel | Closes it and focuses the search button; while a search is running, the first press stops the search (the panel stays open) and the next press closes the panel |
| Outline panel | Closes it and focuses the outline button |
| Zen mode | Leaves zen mode |

In zen mode the search and outline panels are not shown, so `Escape` leaves zen
mode first. With nothing open, `Escape` does nothing: the document stays as it is.
When a page of the grid has the focus, entering and leaving zen mode leaves the focus
on that page; otherwise zen mode takes the focus (and gives it back to the **Zen**
button when you leave).
The **Back** button (top left of the viewer) is the way to return to the start
screen. (Up to version 2.0.x, `Escape` with nothing open also returned to the
start screen; since 2.1.0 it no longer does.)

## Text fields

Inside a text field (search, jump to page, columns, password), keys are for typing.
`Enter` runs the field's action (search, go to page, open the document; in the search field, with an unchanged word, it goes to the next match) and
`Escape` leaves the field: it stops a running search (and, when none runs, closes the search panel), cancels the password
prompt, or returns the focus to the viewer for the other fields. `Tab` moves to the
next control. The search panel is opened with the 🔍 button in the viewer toolbar and
places the cursor in its field.
