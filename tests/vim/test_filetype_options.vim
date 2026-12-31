execute 'source ' . fnameescape($DOTFILES_VIM_CONFIG)
setglobal list foldlevel=4
setlocal list foldlevel=4

file audit-go
setfiletype go
let go_buffer = bufnr()
call assert_equal(0, &l:list, 'Go hides whitespace')
call assert_equal(1, &g:list, 'Go does not change the global default')

enew
setfiletype python
call assert_equal(1, &l:list, 'A new non-Go buffer restores whitespace')
execute 'buffer ' . go_buffer
call assert_equal(0, &l:list, 'Re-entering Go reapplies its option')

split
enew
setfiletype python
call assert_equal(1, &l:list, 'A split does not inherit Go whitespace policy')
let other_buffer = bufnr()
wincmd p
call assert_equal(0, &l:list, 'The original Go window keeps its policy')
execute 'bdelete ' . other_buffer
call assert_equal(0, &l:list, 'Closing an unfocused split preserves Go whitespace policy')
if has('nvim')
  let float_buffer = nvim_create_buf(v:false, v:true)
  let float_window = nvim_open_win(float_buffer, v:false, {'relative': 'editor', 'row': 1, 'col': 1, 'width': 10, 'height': 3})
  call nvim_win_close(float_window, v:true)
  call assert_equal(0, &l:list, 'Closing an unfocused float preserves Go whitespace policy')
endif
enew
setfiletype python
call assert_equal(1, &l:list, 'Switching away in the same window still restores whitespace')
execute 'buffer ' . go_buffer
call assert_equal(0, &l:list, 'Re-entering Go after unfocused close reapplies whitespace policy')

file audit-snippets
set filetype=snippets
let snippets_buffer = bufnr()
call assert_equal(0, &l:foldlevel, 'Snippets start folded')
call assert_equal(4, &g:foldlevel, 'Snippets do not change the global default')
split
enew
setfiletype python
let snippets_other = bufnr()
wincmd p
execute 'bdelete ' . snippets_other
call assert_equal(0, &l:foldlevel, 'Closing an unfocused split preserves snippet folding')
if has('nvim')
  let float_buffer = nvim_create_buf(v:false, v:true)
  let float_window = nvim_open_win(float_buffer, v:false, {'relative': 'editor', 'row': 1, 'col': 1, 'width': 10, 'height': 3})
  call nvim_win_close(float_window, v:true)
  call assert_equal(0, &l:foldlevel, 'Closing an unfocused float preserves snippet folding')
endif
enew
setfiletype python
call assert_equal(4, &l:foldlevel, 'A new non-snippet buffer restores fold level')
execute 'buffer ' . snippets_buffer
call assert_equal(0, &l:foldlevel, 'Re-entering snippets reapplies folding')
set filetype=go
call assert_equal(4, &l:foldlevel, 'Changing filetype restores snippet folding')
call assert_equal(0, &l:list, 'Changing filetype applies Go whitespace policy')
set filetype=python
call assert_equal(1, &l:list, 'Changing filetype restores Go whitespace policy')

setlocal nolist foldlevel=7
doautocmd BufWinEnter
call assert_equal(0, &l:list, 'Unrelated local whitespace preferences survive')
call assert_equal(7, &l:foldlevel, 'Unrelated local folding preferences survive')
call assert_equal(1, &g:list, 'Global whitespace remains unchanged')
call assert_equal(4, &g:foldlevel, 'Global folding remains unchanged')

" Four-space indentation overrides match .editorconfig for languages edited in this repo.
for ft in ['rust', 'qml', 'qmljs', 'ps1', 'python']
  enew
  execute 'setfiletype ' . ft
  call assert_equal(4, &l:shiftwidth, ft . ' uses 4-space shiftwidth')
  call assert_equal(4, &l:tabstop, ft . ' uses 4-space tabstop')
  call assert_equal(4, &l:softtabstop, ft . ' uses 4-space softtabstop')
endfor

" Use a local register instead of the system clipboard in headless editors.
enew
setfiletype python
setlocal autoindent
let @a = "if ready:\n    first()\n    second()\ndone()"
execute 'inoremap <C-v> ' . substitute(maparg('<C-v>', 'i'), '+$', 'a', '')
execute "normal i\<C-v>\<Esc>"
call assert_equal(split(@a, "\n"), getline(1, '$'), 'Pasting preserves Python indentation')

" Fold labels count all lines and fit display columns rather than UTF-8 bytes.
set encoding=utf-8
enew
setlocal foldmethod=marker foldlevel=0 tabstop=4
call setline(1, ["a\tb\t界\tx {{{", 'body', '}}}'])
normal! zM
call assert_match('^a   b   界  x', foldtextresult(1), 'Tabs advance to the next display stop')
for header in [repeat('界', 100), repeat("e\u0301", 100), "\t" . repeat('wide 界 ', 40)]
  call setline(1, [header . ' {{{', 'body', '}}}'])
  normal! zM
  let label = foldtextresult(1)
  call assert_match('3 $', label, 'The fold includes both boundary lines')
  call assert_equal(winwidth(0) - getwininfo(win_getid())[0].textoff,
        \ strdisplaywidth(label), 'Unicode fold labels fill the text area')
  if header =~# '^e'
    let visible = strdisplaywidth(label) - 2
    call assert_equal(repeat("e\u0301", visible) . '3 ', label, 'Keep every visible accent')
  endif
endfor
vsplit
vertical resize 12
let label = foldtextresult(1)
call assert_equal(winwidth(0) - getwininfo(win_getid())[0].textoff,
      \ strdisplaywidth(label), 'Fold labels fit narrow splits')
close

if !empty(v:errors)
  for message in v:errors
    echoerr message
  endfor
  cquit
endif
qa!
