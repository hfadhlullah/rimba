# A GTK3 window that is a drag source offering a real file as text/uri-list, like a file
# manager does. Prints its X window id; lives 60 s.
import gi, sys, time
gi.require_version('Gtk', '3.0')
from gi.repository import Gtk, Gdk, GLib
path = sys.argv[1]
win = Gtk.Window(title='filesrc')
win.set_default_size(260, 36)
win.move(0, 860)
box = Gtk.EventBox()
label = Gtk.Label(label='drag me: ' + path.split('/')[-1])
box.add(label)
win.add(box)
tl = Gtk.TargetList.new([])
tl.add_uri_targets(0)
box.drag_source_set(Gdk.ModifierType.BUTTON1_MASK, [], Gdk.DragAction.COPY)
box.drag_source_set_target_list(tl)
def on_data(w, ctx, sel, info, t):
    sel.set_uris(['file://' + path])
box.connect('drag-data-get', on_data)
box.connect('drag-begin', lambda *a: print('drag-begin', flush=True))
box.connect('drag-end', lambda *a: print('drag-end', flush=True))
box.connect('drag-data-get', lambda *a: print('drag-data-get', flush=True))
win.connect('destroy', Gtk.main_quit)
win.show_all()
GLib.timeout_add_seconds(90, Gtk.main_quit)
print('ready', flush=True)
Gtk.main()
