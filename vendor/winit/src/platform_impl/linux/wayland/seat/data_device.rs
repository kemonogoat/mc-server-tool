//! Archivos soltados en la ventana. winit 0.30 no lo trae en Wayland; se avisa con los mismos eventos que en X11.

use std::io::{ErrorKind, Read};

use sctk::data_device_manager::data_device::{DataDeviceData, DataDeviceHandler};
use sctk::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use sctk::data_device_manager::data_source::DataSourceHandler;
use sctk::data_device_manager::WritePipe;
use sctk::reexports::calloop::PostAction;
use sctk::reexports::client::protocol::wl_data_device::WlDataDevice;
use sctk::reexports::client::protocol::wl_data_device_manager::DndAction;
use sctk::reexports::client::protocol::wl_data_source::WlDataSource;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Proxy, QueueHandle};
use tracing::warn;

use crate::dpi::LogicalPosition;
use crate::event::WindowEvent;
use crate::platform_impl::common::uri_list;
use crate::platform_impl::wayland::state::WinitState;
use crate::platform_impl::wayland::{self, DeviceId};

fn drag_offer(device: &WlDataDevice) -> Option<DragOffer> {
    device.data::<DataDeviceData>()?.drag_offer()
}

fn has_files(offer: &DragOffer) -> bool {
    offer.with_mime_types(|types| types.iter().any(|t| t == uri_list::MIME))
}

impl WinitState {
    /// Durante el arrastre no llegan eventos del puntero: se envían desde aquí para saber sobre qué se suelta.
    fn drag_moved(&mut self, surface: &WlSurface, x: f64, y: f64) {
        let window_id = wayland::make_wid(surface);
        let scale_factor = match self.windows.get_mut().get(&window_id) {
            Some(window) => window.lock().unwrap().scale_factor(),
            // El marco de la ventana u otra superficie.
            None => return,
        };
        let device_id = crate::event::DeviceId(crate::platform_impl::DeviceId::Wayland(DeviceId));
        let position = LogicalPosition::new(x, y).to_physical(scale_factor);
        self.events_sink
            .push_window_event(WindowEvent::CursorMoved { device_id, position }, window_id);
    }
}

impl DataDeviceHandler for WinitState {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        device: &WlDataDevice,
        x: f64,
        y: f64,
        surface: &WlSurface,
    ) {
        let Some(offer) = drag_offer(device) else { return };
        if has_files(&offer) && self.windows.get_mut().contains_key(&wayland::make_wid(surface)) {
            offer.accept_mime_type(offer.serial, Some(uri_list::MIME.into()));
            // Solo copiar: con «mover», el gestor de archivos borraría el original.
            offer.set_actions(DndAction::Copy, DndAction::Copy);
            self.drag_moved(surface, x, y);
        } else {
            offer.accept_mime_type(offer.serial, None);
            offer.set_actions(DndAction::empty(), DndAction::empty());
        }
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        device: &WlDataDevice,
        x: f64,
        y: f64,
    ) {
        if let Some(offer) = drag_offer(device).filter(has_files) {
            self.drag_moved(&offer.surface, x, y);
        }
    }

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, conn: &Connection, _: &QueueHandle<Self>, device: &WlDataDevice) {
        let Some(offer) = drag_offer(device) else { return };
        let window_id = wayland::make_wid(&offer.surface);
        if !has_files(&offer) || !self.windows.get_mut().contains_key(&window_id) {
            offer.destroy();
            return;
        }
        let pipe = match offer.receive(uri_list::MIME.into()) {
            Ok(pipe) => pipe,
            Err(err) => {
                warn!("Failed to receive the dropped files: {err}");
                offer.destroy();
                return;
            },
        };
        // El origen no escribe hasta que le llega la petición.
        let _ = conn.flush();

        let mut data = Vec::new();
        let failed = offer.clone();
        let source = self.loop_handle.insert_source(pipe, move |_, file, state| {
            let mut buf = [0; 4096];
            // SAFETY: solo se lee; el descriptor sigue abierto.
            match unsafe { file.get_mut() }.read(&mut buf) {
                Ok(0) => {},
                Ok(n) => {
                    data.extend_from_slice(&buf[..n]);
                    return PostAction::Continue;
                },
                Err(err) if matches!(err.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => {
                    return PostAction::Continue
                },
                Err(err) => warn!("Failed to read the dropped files: {err}"),
            }
            for path in uri_list::parse(&data) {
                state.events_sink.push_window_event(WindowEvent::DroppedFile(path), window_id);
            }
            // Terminar sin una acción acordada es un error de protocolo y cerraría la conexión.
            if offer.selected_action == DndAction::Copy {
                offer.finish();
            }
            offer.destroy();
            PostAction::Remove
        });
        if let Err(err) = source {
            warn!("Failed to wait for the dropped files: {err}");
            failed.destroy();
        }
    }
}

impl DataOfferHandler for WinitState {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }

    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}

// winit nunca ofrece datos, pero el gestor lo exige.
impl DataSourceHandler for WinitState {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: String,
        _: WritePipe,
    ) {
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

sctk::delegate_data_device!(WinitState);
